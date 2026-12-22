# Phase 31 — Explicit SIMD & Masks

> **Revision:** 3 · **Spec:** frozen
> **Implementation status:** Done — detalhes e histórico: [`docs/status/phase-31.md`](../status/phase-31.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 3 (frozen) — rev 3 aligns the text with the implementation; no behaviour changed (A31-09, A31-11). (1) §3 is conceptual: the realized nodes are `VecCtor`, `VecBinOp`, `VecSwizzle`, `VecReduceAdd`, `SimdReduce`, `SimdCompare`, `SimdSelect`, `MaskTest`, `SimdLoad` (HIR) and `Rvalue::SimdStore` (MIR); there is no `SimdCtor`, `SimdBinOp`, `SimdShuffle` or `Stmt::SimdStore`. **E3001** has no emitter. (2) §4: `simd`/`mask` never convert implicitly to `vec`/`mat`, with one recorded exception: `shuffle(v, const_indices)` accepts a `vec` operand and returns a `simd`. CHANGELOG 2026-11-06.
>

</details>
> **Dependencies:** Phase 30 (vector types/lowering), Phase 3 (type system),
> Phase 6 (MIR)
> **Inputs:** `vec`/`mat` infrastructure, type tables, HIR/MIR, both backends
> **Outputs:** `simd<T,N>` and `mask<N>` value types; lane arithmetic;
> comparisons; `select`/`any`/`all`/`none`; load/store; shuffle; reductions.
> **Estimate:** 6–8 weeks

---

## 1. Objective

Add **explicit data-parallel** types. Unlike mathematical vectors, `simd<T,N>`
denotes `N` *independent* lanes; `vec<T,N>` denotes one mathematical object. They
may share physical representation but remain semantically distinct (design §3).
This phase adds arithmetic, comparisons returning `mask<N>`, selection,
`any`/`all`/`none`, safe load/store, compile-time shuffle, and reductions.

---

## 2. Scope

**In scope**
<a id="P31.2.1"></a>

- `TyKind::Simd(element, lanes)` and `TyKind::Mask(lanes)`.
<a id="P31.2.4"></a>
<a id="P31.2.5"></a>
<a id="P31.2.6"></a>
<a id="P31.2.7"></a>
<a id="P31.2.8"></a>

- `simd<T,N>` values; lane-wise `+ - * /` and unary `-`.
<a id="P31.2.9"></a>

- Comparisons (`== != < <= > >=`) on `simd<T,N>` returning `mask<N>`.
<a id="P31.2.10"></a>
<a id="P31.2.11"></a>

- `any(mask)`, `all(mask)`, `none(mask)`, `select(mask, a, b)`.
<a id="P31.2.15"></a>
<a id="P31.2.16"></a>
<a id="P31.2.17"></a>

- `simd_load<T,N>(slice, index)` and `simd_store(slice, index, values)` with
  bounds checking; aligned/masked variants are internal distinctions only.
<a id="P31.2.19"></a>

- `shuffle(v, const_indices)` (compile-time indices; dynamic permutes deferred).
<a id="P31.2.21"></a>
<a id="P31.2.22"></a>

- Reductions `reduce_add`, `reduce_min`, `reduce_max` (and `reduce_and`/`reduce_or`
  for integer lanes).
<a id="P31.2.14"></a>
<a id="P31.2.24"></a>

- `simd<T,N>` and `mask<N>` are `copy` types; safe lane indexing.

**Out of scope**
- Gather/scatter (Phase 34), dynamic permutes, native width (`simd<T, native>`),
  saturating arithmetic, widen/narrow/half precision (Phase 34).
- Explicit `@align`-driven aligned loads (Phase 32) — this phase uses
  compiler-proven alignment only.

---

## 3. Data model

<a id="P31.3.1"></a>

```text
TyKind::Simd(TyId, i64)                   // element, lanes (>0)
TyKind::Mask(i64)                         // lanes (>0)

// HIR
Expr::SimdCtor   { element, lanes, args }
Expr::SimdBinOp  { op, lhs, rhs, ty }     // ty is Simd or Mask (bitwise)
Expr::SimdCompare{ op, lhs, rhs, ty }     // ty is Mask
Expr::SimdSelect { mask, if_true, if_false, ty }
Expr::SimdShuffle{ value, lanes, ty }
Expr::SimdLoad   { slice, index, ty }
Expr::SimdReduce { op, value, ty }        // ty is scalar
Expr::SimdStore  { slice, index, value }

// MIR (design §53)
Rvalue::SimdBinOp { op, lhs, rhs, element, lanes, ty }
Rvalue::SimdCompare { op, lhs, rhs, lanes, ty }
Rvalue::SimdSelect { mask, if_true, if_false, lanes, ty }
Rvalue::SimdShuffle { value, lanes, ty }
Rvalue::SimdReduce { op, value, ty }
Stmt::SimdStore { slice, index, value }
```

`mask<N>` lowers to `<N x i1>` internally on LLVM (design §54) and to a
`uint8_t f[N]` struct in C.

---

## 4. Interfaces

<a id="P31.2.2"></a>
<a id="P31.2.18"></a>

```text
simd_type(element, lanes) -> TyId | error(E3003)
mask_type(lanes) -> TyId | error(E3003)

type_simd_compare(op, a, b) -> TyId | error
    simd<T,N> op simd<T,N> -> mask<N>
type_select(mask, a, b) -> TyId | error
    mask<N> x simd<T,N> x simd<T,N> -> simd<T,N>
type_load(slice, index, element, lanes) -> TyId
    Slice<U> + index must cover N lanes of T (T == U); bounds-checked
```

**Postconditions**
- `simd_load`/`simd_store` are bounds-safe (E-bounds uses `tn_bounds_check`).
- Reductions return the lane element type.
<a id="P31.2.12"></a>

- `mask<N>` is only produced by comparisons/`mask` built-ins and consumed by
  `select`/`any`/`all`/`none`.
<a id="P31.2.12a"></a>

- In memory a `mask<N>` occupies N bytes, each 0 or 1, alignment 1; the layout is not a
  stable C ABI (E3203 in `@repr(C)`, Phase 32).
<a id="P31.2.13"></a>

- `simd`/`mask` never implicitly convert to `vec`/`mat` or each other.

---

## 5. Algorithm

### 5.1 Typing
1. Parse `simd<T,N>`/`mask<N>` as builtin ct-int type constructors (same
   mechanism as `vec`/`mat`).
2. `check_binary`/`check_unary`: lane-wise typing; result lanes must match.
3. `check_call`: `any/all/none/select/simd_load/simd_store/shuffle/reduce_*`.

### 5.2 HIR/MIR
- Lower to the rvalues above; keep the element type and lane count attached.
- `simd_load`/`simd_store` lower to a bounds check plus vector load/store; a
  dynamic index uses the existing `tn_bounds_check`.

### 5.3 Codegen
- **LLVM:** `simd<T,N>` → `<N x T>`; `mask` → `<N x i1>`; comparisons →
  `fcmp`/`icmp` producing vector `i1`; `select` → `select`; `shuffle` →
  `shufflevector`; reductions → `llvm.vector.reduce.*`.
- **C:** load/store into a `{ T f[N]; }` struct and loop lane-wise; comparisons
  fill a `{ uint8_t f[N]; }`; `select`/`any`/`all`/`none`/reductions loop.

### 5.4 Target legalization
<a id="P31.5.4"></a>

- A fixed `N` may be larger than the target register: lower to multiple registers
  or scalar iteration. Semantics never change (design §37).

### 5.5 LLVM lowering reference (frozen)

Pinned to LLVM 22.1.0 (`LangRef`).

<a id="P31.2.20"></a>
<a id="P31.2.23"></a>

| Our operation | LLVM IR | Notes |
|---|---|---|
| `simd<T,N>` | `<N x T>` | Fixed-length vector. |
| `mask<N>` | `<N x i1>` | Vector of `i1`; matches `select`'s `selty`. |
| lane `+ - * /` | vector `add`/`sub`/`mul`/`sdiv` or `fadd`/`fsub`/`fmul`/`fdiv` | |
| `a > b` etc. | `fcmp`/`icmp` `<pred> <N x T> %a, %b` → `<N x i1>` | Predicate from the source operator. |
| `select(m,a,b)` | `select <N x i1> %m, <N x T> %a, <N x T> %b` | Per-lane selection (design §30). |
| `shuffle(v,[...])` | `shufflevector <N x T> %v, <N x T> poison, <M x i32> <mask>` | Constant mask. |
| `simd_load/store` | `load`/`store <N x T>` at a bounds-checked address | Use `getelementptr` + `tn_bounds_check`. |
| `reduce_add(v)` | `llvm.vector.reduce.add.v{N}<T>` → `T` | `declare i32 @llvm.vector.reduce.add.v4i32(<4 x i32>)`. |
| `reduce_min/max(v)` | `llvm.vector.reduce.smin/smax/umin/umax/fmin/fmax.*` | Integer vs float variants. |
| `reduce_and/or(v)` | `llvm.vector.reduce.and/or.*` | Integer lanes only. |
| `any/all/none(mask)` | reduce the `<N x i1>` (`or`/`and`) then test | `none` is `!any`. |

Constraints from the reference:

- **Scalable vectors are out of scope.** Only fixed `<N x T>`/`<N x i1>` is
  generated; `vscale` types are not emitted.
- `select` accepts `i1` **or** `<N x i1>`; a vector condition selects per lane,
  which is exactly `mask<N>` semantics.
- `shufflevector` mask elements must be constant for fixed vectors; dynamic
  permutes are deferred (design §35).
- `extractelement`/`insertelement` out of range yields `poison`; lane access is
  therefore guarded by static bounds or `tn_bounds_check`.

---

## 6. Invariants

<a id="P31.6.1"></a>

1. Lane counts are static and positive; `simd<T,N>`/`mask<N>` never unify with
   different `N`.
2. Arithmetic is lane-wise; no cross-lane reduction except explicit reductions.
<a id="P31.6.3"></a>

3. `simd_load`/`simd_store` are bounds-checked and never read padding lanes.
4. `simd` and `vec` remain semantically distinct even if lowered identically.
5. Every new rvalue is verifier-checked and analysis-walked.
<a id="P31.6.6"></a>

6. C and LLVM outputs agree (differential).

---

## 7. Diagnostics

<a id="P31.7.1"></a>

| Code | Meaning |
|---|---|
| E3003 | invalid or unsupported SIMD lane count |
| E3004 | invalid shuffle lane |
| E3001 | incompatible SIMD element/lane types |
| E-bounds | dynamic load/store index out of range (runtime abort) |
| E0307 | wrong argument count/type for a SIMD built-in |

---

## 8. Test plan

| Category | Cases |
|---|---|
| run-pass | lane arithmetic, compare→mask, select, any/all/none, load/store, shuffle, reductions |
| compile-fail | E3003 (0/negative lanes), E3001 (lane mismatch), E3004 (bad shuffle) |
| runtime-fail | out-of-range `simd_load`/`simd_store` aborts (bounds check) |
| codegen-check | `simd<f32,8>` on a 4-wide target via multi-register/scalar fallback |
| mir-check | verifier + analyses cover the new rvalues |

---

## 9. Acceptance (DoD)

1. `simd<T,N>`/`mask<N>` type-check with static lanes.
2. Lane arithmetic, comparisons, selection, load/store, shuffle, and reductions
   work on both backends with identical output.
3. Bounds checks are emitted for dynamic load/store.
4. `fmt`/`clippy` clean; differential suite green.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| `mask` ABI differs from `simd` | Freeze `<N x i1>` (LLVM) and byte-mask (C); test differentially. |
| Multi-register legalization | Start with scalar fallback for unsupported widths; never change semantics. |
| Overlap with Phase 30 lowering | Share the vector lowering helpers; keep the type model separate. |

---

## 11. Frozen decisions

1. `simd<T,N>` is a distinct type from `vec<T,N>` (design §3, §61).
2. Comparisons return `mask<N>`; `select`/`any`/`all`/`none` are the mask API.
3. Loads/stores are bounds-safe by default (design §31, §59).
4. Shuffles use compile-time indices in this phase.
5. Fixed lane counts come before target-native widths (design §38, §61).
6. Reductions return scalars.

---

## 12. Open decisions

- Whether `simd<T,N>` permits arbitrary logical `N` or a restricted set.
- Whether masked load/store expose a user-facing API in this phase or later.
- Whether `reduce_and`/`reduce_or` are included initially.
<a id="P31.2.3"></a>

- Exact element-type set for SIMD (all integer widths + floats).
