# Phase 30 — Native Vectors & Matrices

> **Revision:** 13 · **Spec:** frozen
> **Implementation status:** Done — rev 13 (LLVM), detalhes e histórico: [`docs/status/phase-30.md`](../status/phase-30.md)

<!-- revision-notes -->
> **Revision:** 13 (frozen) — constructor parity and qualified math primitives.

> **Revision:** 12 (frozen) — mixed scalar and vector or SIMD operands for `min` and `max`.

> **Revision:** 11 (frozen) — checked scalar bounds for vector and SIMD clamp.

> **Revision:** 10 (frozen) — vector composition and checked matrix access on LLVM.

> **Revision:** 9 (frozen) — writable vector components and stable norms on LLVM. The [graphics plan](../status/math-games-3d.md) specifies future camera conventions separately from the native matrix layout.

<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 8 (frozen) — rev 8 decides the integer arithmetic policy of vector and `simd` values (A30-11). `+`, `-` and `*` on integer lanes **wrap around** (two's complement), deliberately unlike the scalar forms, which trap (Phase 03 rev 17): a vector is the opt-in performance form, and saturating arithmetic (Phase 34) is the checked alternative. `/` and `%` with **any zero lane**, a signed `MIN / -1` in any lane, and a shift whose count in any lane is negative or at least the lane width **trap** with the scalar diagnostics (division by zero, arithmetic overflow, shift count); they are never the undefined result of the LLVM vector instruction. Float lanes are IEEE and never trap. The frozen C backend does not implement the guards, so on it these three cases remain undefined; the LLVM backend is the reference (fixtures `tests/vectors/simd_int_*`). CHANGELOG 2026-11-06.
>
> **Revision:** 7 (frozen) — rev 7 aligns the text with the implementation; no behaviour changed (A30-09, A30-10, A30-12). (1) §2/§5.3: the `vecN(...)` constructor takes one scalar (splat) or exactly `N` scalars; **composition** from vectors (`vec3(xy, z)`) is not implemented and is **E0301**. (2) §2: `mat OP scalar` is accepted for every arithmetic operator, element-wise (`m + 1.0`, `1.0 - m`, `s / m`, `m % s` included), a superset of the `*` and `/` the text names; no operator is rejected for being outside that pair. (3) §3 is conceptual: the realized HIR nodes are `VecCtor{splat}`, `VecSwizzle`, `VecBinOp`, `VecReduceAdd`, `FloatSqrt`, `MatCtor{cols}`, `MatColumn` and `MathUnary`/`MathBinary`; there is no `VecShuffle`, `MatMul`, `VecIntrinsic` or `VecSplat` node. CHANGELOG 2026-11-06.
>
> **Revision:** 6 (frozen) — rev 6 adds the `vec`/`mat` **lane ceiling**
> (A30-08, D2/RC-11): `vec<T,N>` requires `N` in `1..=64` (**any** `N`, so
> `vec3` stays legal) and `mat<T,R,C>` requires `R ≥ 1`, `C ≥ 1` and
> `R·C ≤ 64`. With a numeric element of at most 8 bytes the total size is then
> at most `64·8 = 512` bytes, so no separate size rule is needed; a violation is
> **E3003**, the code the `simd<T,N>` ceiling (Phase 34 rev 5) and §7 already
> use — no new code. `mat4x4` (16 lanes) and `mat<f64,8,8>` (64 lanes, 512 B)
> pass. Alignment needs no rule of its own: D2 already defines
> `align = min(next_pow2(total), 16)`. This closes the "lane ceiling" half of
> **RC-11** that `ROOT_CAUSES.md` had left pending a Decision Matrix; the
> alignment half was already resolved by D2 (rev 5). Recorded in
> `docs/plans/CHANGELOG.md`.
> **Revision:** 5 (frozen) — rev 5 fixes the `vec`/`mat` layout (D2, RC-11):
> `total = sizeof(T)·lanes`, `align = min(next_pow2(total), 16)`,
> `size = round_up(total, align)`, interior flat/contiguous with end padding;
> `vec3<f32>` = 16/16, `mat3<f32>` = 48/16, `mat4<f32>` = 64/16. Both backends
> must agree and a size overflow is **E0314**. **Note:** `vec3` changes from 12
> to 16 bytes and `mat3`/`mat4` change their alignment, so `size_of`/`align_of`
> change for existing programs. Recorded in `docs/plans/CHANGELOG.md`.
> **Revision:** 4 (frozen) — rev 4 fixes the operator, element and math-built-in
> rules (§2.14–2.20): a `vec`/`mat` element is an integer, unsigned integer or
> float kind; only `+ - * /` and unary `-` are defined (`%`, the bitwise/shift
> operators and `~` are not); `vec == vec`/`!=` yield `bool` (true iff every lane
> is equal) and the ordering operators are undefined for a vector; the math
> built-ins split into a float-only group and an int-or-float group. The audit
> found the previous text under-specified against the backends (A30-02, A30-04).
> Recorded in `docs/plans/CHANGELOG.md`.
> **Revision:** 3 (frozen) — rev 3 freezes the `matN(...)` constructor convention
> (`N` column vectors, or a single scalar diagonal) and closes that open item;
> rev 2 moves `distance`/`reflect`/`lerp` from
> "In scope" to "Out of scope"/Open decisions (they were never implemented; the
> banner was inconsistent with the code). Recorded in `docs/plans/CHANGELOG.md`.

</details>
> **Dependencies:** Phase 3 (type system), Phase 4 (HIR), Phase 6 (MIR), Phase 22
> (generics/monomorphization)
> **Inputs:** AST + `TypeRef`, type tables, HIR, MIR, both codegen backends
> **Outputs:** `vec<T,N>` and `mat<T,R,C>` value types with compile-time
> dimensions; constructors; indexing; component access/swizzles; component-wise
> operators; scalar broadcasting; `dot`/`cross`/`length`/`normalize`; matrix
> multiplication/transpose; LLVM vector lowering; C scalar fallback.
> **Estimate:** 8–12 weeks

---

## 1. Objective

Add **mathematical** vector and matrix value types with dimensions that are part
of the static type, so ordinary math code (game engines, scientific code) is
ergonomic and lowers to SIMD without hand-written intrinsics. This phase covers
design stages 1–4: types, constructors, indexing, component-wise operators,
scalar broadcasting, swizzles, vector math built-ins, matrices, and LLVM vector
lowering with a C scalar fallback.

This phase deliberately does **not** add explicit `simd<T,N>` (Phase 31),
attributes/alignment (Phase 32), or auto-vectorization (Phase 34).

---

## 2. Scope

**In scope**
<a id="P30.2.1"></a>

- `TyKind::Vector(element, lanes)` and `TyKind::Matrix(element, rows, cols)` with
  `lanes`, `rows`, `cols` as compile-time `i64` constants.
<a id="P30.2.2"></a>

- Compile-time integer type arguments in the surface syntax: `vec<f32,3>`,
  `mat<f32,4,4>` (a `Const(i64)` type-ref). This is a **builtin special case**,
  not general const generics.
<a id="P30.2.3"></a>

- Convenience aliases `vec2/vec3/vec4`, `ivec2/ivec3/ivec4`,
  `uvec2/uvec3/uvec4`, `mat2/mat3/mat4`.
<a id="P30.2.6"></a>
<a id="P30.2.7"></a>
<a id="P30.2.8"></a>

- The component-wise and vector math primitives (including transpose)
  are also available through `std.math` with identical typing and semantics.
- Constructors (rev 13). Both `vecN` and `vec<T,N>` accept one scalar
  (splat), or scalars and vectors of the element type with total width N.
  Both `matN` and `mat<T,R,C>` accept `R*C` scalars in column order or `C`
  column vectors of R lanes. A square matrix also accepts a single scalar
  on its diagonal, with all other entries zero. Evaluate every argument
  exactly once in source order.
  `m[c]` and `m.col(c)` return a column, `m.row(r)` a row.
  `m[c]` and `m[c][r]` can be assigned through a writable matrix. The
  methods return values. Indices are integers, checked against the
  corresponding dimension even with row-major field storage. (rev 10)
<a id="P30.2.9"></a>

- Component access `.x/.y/.z/.w` and swizzles `.xy/.xyz/.zyx/.wzyx/...`.
<a id="P30.2.11"></a>
<a id="P30.2.12"></a>

- Static and dynamic indexing `v[i]`, with bounds checks for dynamic indices.
  Mutable vectors support stores to a component, index or swizzle. Evaluate
  indices once. Read all source lanes before committing a swizzle and reject
  repeated destination lanes (E3004), including aliases. Compound assignments
  use the corresponding binary operation when its result fits the target,
  including vector and matrix scaling. (rev 9)
<a id="P30.2.13"></a>
<a id="P30.2.14"></a>
<a id="P30.2.15"></a>
<a id="P30.2.16"></a>
<a id="P30.2.17"></a>

- Component-wise `+ - * /` and unary `-`; scalar broadcasting on both sides. A
  `vec`/`mat` element is an integer, unsigned integer, or float kind. `%`, the
  bitwise/shift operators and `~` are not defined for a `vec`/`mat`; `==`/`!=`
  on a `vec` yield `bool` (true iff every lane is equal), and the ordering
  operators (`< <= > >=`) are not defined. (rev 4)
<a id="P30.2.18"></a>
<a id="P30.2.19"></a>

- Component-wise math built-ins. `sqrt`, `sin`, `cos`, `tan`, `floor`, `ceil`,
  `round` and `trunc` require a **float** element; `abs`, `min`, `max` and
  `clamp` accept an integer or float element. For `clamp(v, low, high)` on
  a vector or SIMD value, each bound independently has the type of `v` or
  its scalar element type. Evaluate arguments once, in order, and broadcast
  scalar bounds across lanes. The result keeps the type of `v`. (rev 11)
  For `min(a, b)` and `max(a, b)`, a numeric `vec<T, N>` or `simd<T, N>`
  accepts a scalar `T` on either side. Evaluate both arguments once from
  left to right, then apply the scalar operation in that order to each
  lane. The result retains the vector kind, element type and width.
  Two vector operands must match in all three respects. (rev 12)
<a id="P30.2.20"></a>

- Vector built-ins. `dot`, `cross` and `length_squared` accept an integer or
  float element; `length`, `normalize` and `normalize_or_zero` require a
  **float** element. Avoid intermediate overflow and underflow for finite
  nonzero vectors. The safe variant returns a zero vector for a zero or
  non-finite input. Ordinary normalization retains IEEE division semantics
  for degenerate inputs. (rev 9)
<a id="P30.2.22"></a>
<a id="P30.2.25"></a>

- Matrix operations: `mat * vec`, `mat * mat`, `mat * scalar`, `mat / scalar`,
  `transpose`.
- HIR/MIR preserve high-level vector/matrix operations (design §13).
- LLVM lowering to `<N x T>` arithmetic and `shufflevector`; C scalar fallback.

**Out of scope**
- Explicit `simd<T,N>`/`mask<N>` (Phase 31).
- `@align`/`@repr`/`@fast_math` attributes (Phases 32–33).
- `determinant`/`inverse` beyond the library-shaped intrinsics listed above
  (deferred to a standard-math library or a later phase).
- `distance`/`reflect`/`lerp` (moved here in rev 2; see §12 Open decisions).
- Auto-vectorization, gather/scatter, target-native widths (Phases 33–34).
- General const generics (`function f<T, N>`); only concrete lane counts are
  representable. Design §47 fallback is authoritative.

---

## 3. Data model

<a id="P30.3.1"></a>
<a id="P30.3.2"></a>

```text
TyKind::Vector(TyId, i64)                 // element type, lanes (>0)
TyKind::Matrix(TyId, i64, i64)            // element type, rows (>0), cols (>0)

TypeRefKind::Const(i64)                   // compile-time int type argument

// HIR (design §14–15)
Expr::VecCtor   { element: TyId, lanes: i64, args: List<Expr> }
Expr::MatCtor   { element: TyId, rows: i64, cols: i64, args: List<Expr> }
Expr::VecBinOp  { op, lhs, rhs, ty }      // ty is Vector or Matrix
Expr::VecSplat  { value, ty }
Expr::VecShuffle{ value, lanes: List<u32>, ty }
Expr::MatMul    { lhs, rhs, ty }
Expr::VecIntrinsic { name: Symbol, args, ty }

// MIR (design §53)
Rvalue::VectorBinOp { op, lhs: Operand, rhs: Operand, element: TyId, lanes: i64, ty: TyId }
Rvalue::VectorShuffle { value: Operand, lanes: List<u32>, ty: TyId }
Rvalue::MatrixMul { op: MatOp, lhs: Operand, rhs: Operand, element: TyId,
                    rows: i64, inner: i64, cols: i64, ty: TyId }
Rvalue::VecReduce { op: ReduceOp, value: Operand, ty: TyId }   // dot/length
```

Representation is **not** frozen here: `vec3<f32>` is semantically three
components; the backend may use 12 bytes in memory and `<4 x float>` in a
register (design §17). Padding lanes are never observable.

---

## 4. Interfaces

<a id="P30.2.4"></a>
<a id="P30.2.10"></a>
<a id="P30.2.23"></a>
<a id="P30.2.24"></a>

```text
vector_type(element: TyId, lanes: i64) -> TyId | error(E3001/E3003)
matrix_type(element: TyId, rows: i64, cols: i64) -> TyId | error(E3002)

// Typing
type_vec_binop(op, a, b) -> TyId | error
    vec<T,N> op vec<T,N> -> vec<T,N>
    mat<T,R,C> op mat<T,R,C> -> mat<T,R,C>
    vec<T,N> op T        -> vec<T,N>        (broadcast)
    T op vec<T,N>        -> vec<T,N>        (broadcast)
    mat<T,R,C> * T / scalar form -> mat<T,R,C>
    otherwise error (E3001 / E3002)

type_mat_mul(a, b) -> TyId | error
    mat<T,A,B> * mat<T,B,C> -> mat<T,A,C>
    mat<T,R,C> * vec<T,C>   -> vec<T,R>
    otherwise error (E3002)

type_swizzle(vec<T,N>, components) -> TyId | error
    component in {x,y,z,w}, index in 0..N; result lanes == |components|;
    each index must be < N else E3004
```

**Postconditions**
- Every `vec`/`mat` value has a fully static element type and dimensions.
- No implicit conversion between different lanes/rows/cols (E3001/E3002).
- `*` is component-wise for vectors and never means dot product (design §5).
<a id="P30.2.26"></a>

- Vector/matrix values are `is_copy` (`copy` semantics).

---

## 5. Algorithm

### 5.1 Parsing and name resolution

1. Extend `TypeRefKind` with `Const(i64)`. In the type-argument parser, accept an
   integer literal as a `Const` argument in addition to a type.
2. Resolve `vec`/`mat` and the alias names as builtin type constructors in the
   prelude (`seed_prelude`), so `lower_type` can recognise them.
<a id="P30.2.5"></a>

3. Validate arity: `vec` takes exactly `(element, lanes)`; `mat` takes exactly
   `(element, rows, cols)`; lanes/rows/cols must be positive. A **lane ceiling**
   (rev 6) also applies: `vec<T,N>` requires `N` in `1..=64` (any `N`) and
   `mat<T,R,C>` requires `R·C ≤ 64`; the total size is then at most 512 bytes.
   A non-positive count or a count above the ceiling is **E3003** (an
   arity/element error is E3001/E3002).

### 5.2 Type checking

1. `lower_type` builds `TyKind::Vector`/`TyKind::Matrix` from a path with a
   const argument; the alias names map to fixed lane counts (`vec2` →
   `Vector(element, 2)` where the element is inferred/required as `f32` by the
   alias kind, per the alias table in §3).
2. Add `check_binary` arms for vector/matrix operands using `type_vec_binop` and
   `type_mat_mul`; broadcasting inserts an implicit splat at HIR lowering.
3. Add `check_index` arms: a static index must be `< len` (error otherwise); a
   dynamic index yields the element type and lowers to a checked read.
4. Add `check_field` arms for component/swizzle names on vector types.
5. Built-ins (`sqrt`, `dot`, …) are typed in `check_call` by name: scalar
   component-wise built-ins accept a vector operand and return the same shape;
   `dot` returns the element type; `cross` requires 3 lanes.

### 5.3 HIR lowering

- `vecN(...)` → `Expr::VecCtor`; one argument splats; `vec2(xy, z)` composition
  is expressed as a `VecShuffle`/`VecInsert` chain (kept high-level).
- `v.xy` → `Expr::VecShuffle { value: v, lanes: [0,1] }`.
- `a + b` → `Expr::VecBinOp`; `a * scalar` → `Expr::VecBinOp` with a splat.
- `dot/cross/length/normalize` → `Expr::VecIntrinsic`.
- Matrix ops → `Expr::MatMul` / `Expr::VecIntrinsic{transpose}`.

### 5.4 MIR lowering

- Lower the HIR ops to the `Rvalue`s in §3, preserving element/lane metadata.
- `assign_temp` gives the result a local of the vector/matrix type; the verifier
  must see operands through `rvalue_operands`.
- Swizzles lower to `VectorShuffle` (not extract+insert per component).

### 5.5 Codegen

**LLVM (primary):**
<a id="P30.5.1"></a>

- `TyKind::Vector` → `<N x T>`, `TyKind::Matrix` → an aggregate of columns
  (`{ <R x T> x C }` or `[C x <R x T>]`; convention frozen in §11).
- `VectorBinOp` → `fadd`/`fsub`/`fmul`/`fdiv` (float) or `add`/`sub`/`mul`/`sdiv`
  (int) on vector types.
- `VectorShuffle` → `shufflevector` with a constant mask.
- Indexing → `extractelement`; component `x/y/z/w` → `extractelement i32 idx`.
- `MatrixMul` → splat/`fmul`/`fadd`/`fma` sequences over columns.
- `dot`/`length`/`reduce_*` → a documented reduction sequence.

**C (reference, scalar fallback):**
<a id="P30.5.4"></a>

- `TyKind::Vector` → `typedef struct { T f[N]; } tn_vec_{elem}_{N};`
  (`vec3` stores three components; `*_`).
- Component-wise ops and matrix ops expand to scalar loops/expressions. Correct,
  not necessarily fast (design §55).

### 5.6 Backend/ABI notes

- Compiler-chosen alignment only in this phase; alignment becomes observable in
  Phase 32.
- `vec3` memory representation is three elements; no hidden fourth component is
  ever observable (design §17).

### 5.7 LLVM lowering reference (frozen)

Pinned to LLVM 22.1.0 (`LangRef`), the corpus used to derive these mappings.

<a id="P30.5.2"></a>
<a id="P30.5.3"></a>

| Our operation | LLVM IR | Notes |
|---|---|---|
| `vec<T,N>` value | `<N x T>` | Vector of `N` elements of `T`; `N > 0`. |
| component-wise `+ - * /` | `fadd`/`fsub`/`fmul`/`fdiv` (float) or `add`/`sub`/`mul`/`sdiv` (int) on `<N x T>` | Operands and result share the vector type. |
| scalar broadcast / splat | `insertelement` from `poison`, then `shufflevector` with a constant mask | Builds `<N x T>` from one scalar. |
| vector constructor `vecN(a,b,c,..)` | `insertelement` chain, or `shufflevector` for composition | `insertelement <N x T> %v, T %e, i32 idx`. |
| `.x/.y/.z/.w`, `v[i]` (static) | `extractelement <N x T> %v, i32 idx` | Yields `T`. |
| swizzle `v.xyz` / `shuffle(v,[...])` | `shufflevector <n x T> %v, <n x T> poison, <m x i32> <mask>` | Result length = mask length; `poison` for the unused second input. |
| `dot(a,b)` | `fmul <N x T>` then `llvm.vector.reduce.add.v{N}<T>` | `declare T @llvm.vector.reduce.add.vNiT(<N x iT>)`. |
| `length_squared(v)` | `dot(v,v)` | |
| `length(v)` | `sqrt(dot(v,v))` | `llvm.sqrt` / `sqrt` per type. |
| `mat<R,C> * vec<C>` | splat/`fmul`/`fadd` per column | Column-major (design §19–20). |
| `mat * mat` | column-wise `MatMul` lowered to vector ops before IR | |

Constraints from the reference:

- **Scaleable vectors are out of scope.** Only fixed-length `<N x T>` is
  generated; `vscale` types (`<vscale x N x T>`) are not emitted.
- **Memory layout** of `<N x T>` matches an array (packed); element 0 is in the
  least-significant bits on little-endian targets. This is consistent with
  design §17: padding is never an observable mathematical component.
- **`vec`/`mat` layout (rev 5).** `total = sizeof(T) · lanes` (a matrix's
  `rows · cols`), `align = min(next_power_of_2(total), 16)`,
  `size = round_up(total, align)`; the interior is flat and contiguous
  (column-major for a matrix) with padding only at the end. `vec3<f32>` is
  16/16, `mat3<f32>` is 48/16, `mat4<f32>` is 64/16. Both backends must report
  the same `size_of`/`align_of`; a layout size overflow is **E0314**.
- **`shufflevector` masks must be constant** for fixed-length vectors; dynamic
  permutes are deferred (design §35).
- **Out-of-range `extractelement`/`insertelement` yields `poison`**, so our
  static bound checks must prevent it; dynamic indices are bounds-checked.

---

## 6. Invariants

1. `vec<f32,3> + vec<f32,4>` and `mat<f32,3,4> * mat<f32,5,2>` are type errors.
2. `*` on vectors is component-wise; `dot` is explicit.
3. Swizzle indices are `< lanes`; the result has exactly `|components|` lanes.
4. Vector/matrix values are `copy`; they contain no owned resources.
<a id="P30.6.5"></a>

5. Padding lanes are never observable and never read by generated code.
<a id="P30.6.6"></a>

6. High-level vector/matrix operations survive in HIR/MIR until codegen.
<a id="P30.6.7"></a>

7. Every new MIR rvalue is accepted by the verifier and walked by the analyses.
<a id="P30.6.8"></a>

8. C and LLVM backends agree byte-for-byte on program output (differential), except the integer vector division/shift traps of rev 8, which only the LLVM backend implements (the C backend is frozen).

---

## 7. Diagnostics

<a id="P30.2.21"></a>

| Code | Meaning |
|---|---|
| E3001 | incompatible vector dimensions or element mismatch |
| E3002 | incompatible matrix/vector multiplication dimensions |
| E3003 | invalid vector/matrix lane, row, or column count — a non-positive count, a `vec<T,N>` `N` outside `1..=64`, or a `mat<T,R,C>` with `R·C > 64` (the ceiling; total size then ≤ 512 B). Also the `simd<T,N>` ceiling (Phase 34 §7). |
| E3004 | invalid swizzle lane or repeated destination lane |
| E0307 | (existing) wrong argument count/type for a built-in |

Wording intent: report the two shapes and the failing relation, e.g. `expected
left.columns == right.rows; found 3 != 4`.

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | construction, splat, indexing, component access, swizzles, arithmetic, broadcasting, dot/cross/normalize, mat*vec, mat*mat, transpose |
| compile-fail | E3001 (mismatched vec lanes), E3002 (mat inner mismatch vs `count`), E3003 (zero/negative lanes), E3004 (bad swizzle) |
| codegen-check | LLVM `<N x T>` ops + C scalar fallback agree (`check_both`) |
| mir-check | verifier accepts every new rvalue; analyses walk them |

---

## 9. Acceptance (DoD)

1. `vec<T,N>`/`mat<T,R,C>` type-check with compile-time dimensions.
2. Constructors, indexing, swizzles, component-wise ops, broadcasting, and the
   listed built-ins work end-to-end on both backends.
3. Matrix multiplication follows the dimension rules and lowers to vector ops.
4. Differential codegen tests pass; no `fmt`/`clippy` warnings.
5. High-level ops are visible in `--emit-hir`/`--emit-mir`.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Const-int type args leak complexity into generics | Keep them a builtin special case; do not touch `GenericParam`. |
| LLVM `<3 x T>` codegen quality | Represent `vec3` as three components; let LLVM legalize. |
| C fallback layout vs ABI | Keep C representation explicit and tested differentially. |
| Swizzle representation churn | Fix `VectorShuffle(lanes)` early; use it for all component access. |

---

## 11. Frozen decisions

1. `vec<T,N>` and `mat<T,R,C>` dimensions are part of the static type.
2. Compile-time integer type arguments are a builtin feature; generalized const
   generics remain out of scope.
3. `*` on vectors is component-wise; `dot` is explicit.
4. Scalar broadcasting is supported symmetrically.
5. Swizzles lower to a dedicated shuffle op.
6. High-level operations are preserved through HIR/MIR (design §13).
7. `vec3` has exactly three semantic components (design §17).
8. Vectors and matrices are `copy` types.
9. LLVM is the primary performance backend; C may scalarize.
10. Matrix storage is column-major by default (design §19–20); the physical
    layout is an ABI concern frozen in Phase 32.

---

## 12. Open decisions

- Exact alias set (`ivec*`/`uvec*`) and whether aliases are keywords or prelude
  names.
- **`distance`/`reflect`/`lerp` (rev 2).** Moved out of "In scope" during the
  2026-09-16 design review: they were never implemented and are absent from the
  built-in seed list, so the *Done* banner was inconsistent. Decide whether to
  add them as vector built-ins (`distance(a,b) = length(a - b)`,
  `lerp(a,b,t) = a + (b - a)*t`, `reflect(i,n) = i - 2*dot(i,n)*n`) or leave them
  to a standard-math library. Related typing questions (below) are deferred with
  them.
