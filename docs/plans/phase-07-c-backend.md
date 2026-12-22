# Phase 7 — C Backend (Bootstrap / Reference)

> **Revision:** 9 · **Spec:** frozen
> **Implementation status:** Partial — detalhes e histórico: [`docs/status/phase-07.md`](../status/phase-07.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 9 (frozen) — rev 9 (owner request 2026-11-10, surface review item A8: `println(x)` is `print` of the textual form of `x` followed by one line break; it shares the §4.8 surface and the E0313 rule with `print`). Earlier: rev 8 (A07-07): the runtime is compiled once per program and linked, and its source lives once: `runtime_c::GC_RUNTIME` (the collector, regions, locks, pool) and `runtime_c::STD_WRAPPERS` (the `tn_print_*` helpers, `tn_alloc`, `tn_alloc_desc`, `tn_dealloc` and the `tn_*_to_str` wrappers, with `TN_LINK` selecting `static` for the C backend's single translation unit and external linkage for the LLVM runtime). Each backend keeps only what the string ABI forces apart: `tn_string_clone`, `tn_concat_str` and `tn_string_eq`, and the one-line `tn_string` typedef the fragments need first. No behaviour change
>
> **Revision:** 7 (frozen) — rev 7 aligns the text with the implementation; (A07-08, A07-09) The "frozen" runtime names of §4.7 are not the delivered ones: `tn_dealloc` takes one argument (`tn_dealloc(void*)`), there is no `tn_panic` (a fatal condition aborts through the allocator/arithmetic trap helpers), and the conversions are named `tn_bool_to_str`, `tn_i64_to_str`, `tn_u64_to_str` and `tn_f64_to_str`. **E9002** has two unrelated emitters, the C backend's ICE for an unlisted `print` type and the MIR lowering's unresolved bound method; a reader must go by the message. **E0701** has no test that provokes it. The runtime text is duplicated between the two backends (A07-07 stays open). CHANGELOG 2026-11-06.
>

</details>
> **Dependencies:** Phase 6
> **Inputs:** MIR + runtime library
> **Outputs:** C source, compilable with `clang`, `--emit-c`
> **Estimate:** 3–4 weeks

---

## 1. Objective

Provide the **first functional code generator** and a **reference backend** for differential testing. It is simple, transparent, and semantically honest: it must not implement semantics that belong in MIR. The C backend is a debugging oracle for the LLVM backend, not the production target.

---

## 2. Scope

**In scope**
- A total mapping from MIR to C.
- Runtime helpers (print, string, allocation stubs).
- A driver path that writes C, invokes `clang`, and links an executable.
- Differential testing against an interpreter or expected output.

**Out of scope**
- Language semantics not already in MIR.
- Optimizations.
- AST/ HIR → C (forbidden: only MIR → C).

---

## 3. Data model / Interfaces

<a id="P07.3.1"></a>

```text
emit_c(mir: MirBody, runtime_api) -> string
compile_and_link(c_source, runtime_objects, output) -> exit status
```

**Postconditions**
<a id="P07.3.2"></a>

- The generated C is valid C11 and compiles warning-clean under a fixed flag set (`-std=c11 -Wall -Wextra`).
<a id="P07.3.3"></a>

- The mapping is **total**: unknown MIR constructs cause an ICE, never a silent default.
<a id="P07.3.4"></a>

- Behavior is identical to the LLVM backend for all `run-pass` tests.

---

## 4. MIR → C mapping rules

### 4.1 Types
<a id="P07.4.1"></a>

| Type | C representation |
|---|---|
| `bool` | `uint8_t` (0/1) |
| `i8..i64` | `int8_t..int64_t` |
| `u8..u64` | `uint8_t..uint64_t` |
| `f32`/`f64` | `float`/`double` |
| `char` | `uint32_t` (code point) |
| `void` | `void` |
| `string` | `struct { const uint8_t* ptr; size_t len; }` |
| `Tuple` | anonymous struct with one field per element |
| `Array(T,N)` | `T name[N]` |
| `Slice(T)` | `struct { T* ptr; size_t len; }` |
| `Struct(D)` | `struct D` |
| `Enum(D)` | `struct { uint32_t tag; union { ... } payload; }` |
| `Optional(T)` | `struct { uint8_t present; T value; }` |
| `Result(T,E)` | `struct { uint32_t tag; union { T ok; E err; } }` |
| `Range` | `struct { T start; T end; uint8_t inclusive; }` |
| `Func(..)` | function pointer type (params by value/pointer per canonical rules) |

### 4.2 Locals and places
- Every MIR local becomes a C local variable in its function, declared with its C type.
<a id="P07.4.2"></a>

- A `Place{local, proj}` becomes an lvalue expression:
  - `Field(f)` → `.field_f`
  - `Index(t)` → `[t]`
  - `Deref` → `*p`
  - `Downcast(v)` → access into the union member for variant `v`
<a id="P07.4.3"></a>

- `Copy(p)` → the lvalue expression; `Move(p)` → the lvalue expression (C has no move; ownership is enforced before codegen). No zeroing is required because the MIR cannot use a moved value.

### 4.3 Rvalues
<a id="P07.4.4"></a>

| Rvalue | C |
|---|---|
| `Use(op)` | `(op)` |
| `Binary(op,a,b)` | `(a op b)` |
| `Unary(op,a)` | `(op a)` |
| `Aggregate(k, ops)` | compound literal `(T){ ops... }` |
| `Discriminant(p)` | `p.tag` |
| `Payload(p)` | `p.payload.<variant>` |
| `Cast(a,T)` | `(C_T)(a)` |
| `Len(p)` | `p.len` |
| `ReadElement(p,i)` | `p.ptr[i]` |
| `Ref(p, Shared)` | `&(p)` |
| `Ref(p, Mutable)` | `&(p)` |

<a id="P07.4.4b"></a>
- **Integer arithmetic (rev 6, D3/RC-10).** A **scalar** integer `+`/`-`/`*` emits
  `__builtin_{add,sub,mul}_overflow` and calls `tn_arith_trap(0)` on overflow;
  `/`/`%` guard zero (and `MIN / -1`) and call `tn_arith_trap(1)`/`tn_arith_trap(0)`;
  a shift count ≥ the operand width calls `tn_arith_trap(2)`. The LLVM backend
  (Phase 8 §5.4) calls the same runtime trap, so the abort matches (Phase 03 rev 17).

### 4.4 Statements
<a id="P07.4.5"></a>
<a id="P07.4.6"></a>

| MIR | C |
|---|---|
| `Assign(p, rv)` | `p = rv;` |
| `SetDiscriminant(p, v)` | `p.tag = v;` |
| `StorageLive/Dead` | comment only (no storage in C model) |
| `ReadAccess/WriteAccess/EndAccess` | no-op in C; comments only |
| `Drop(p)` | call generated `drop_glue_T(&p)` (no-op until Phase 16) |
| `Alloc{p, storage}` | `p = tn_alloc(sizeof(T), _Alignof(T));` (Phase 16); initially stack/malloc stub |
| `ResolveStorage` | no-op |
| `Nop` | `;` |

### 4.5 Control flow
- `Goto(b)` → `goto bb_b;`
<a id="P07.4.7"></a>

- `Switch` → `switch (value) { case k: goto bb; ... default: goto bb_otherwise; }`
- `Call{callee,args,dest,target}` → `dest = callee(args); goto target;` (for `void`, drop the assignment)
- `Return` → `return <value>;` (function return type from MIR owner)
<a id="P07.4.8"></a>

- `Unreachable` → `__builtin_unreachable();`

<a id="P07.4.9"></a>

Block labels: `bb_<id>:`; each MIR function becomes one C function.

### 4.6 Value/ABI rules (must match the LLVM backend)
<a id="P07.4.10"></a>

- Small `copy` types: by value.
- Large aggregates and `write` accesses: by pointer (an access handle is already a pointer-like `Ref`; C passes the pointer).
- `move`: by value (aggregate copy) for the MVP; the moved-from local is dead by MIR verification.
- `read` of a non-`copy` aggregate: by pointer (the MIR handle is `Ref`, so C uses the pointer).

> **The ABI rules above are frozen for both backends.** Any change is a spec change.

### 4.7 Runtime API
<a id="P07.4.11"></a>

```text
tn_print_str(ptr, len)
tn_print_i32(v)                   // signed decimal
tn_print_i64(v)                   // signed decimal
tn_print_u64(v)                   // unsigned decimal (rev 5)
tn_print_f64(v)
tn_print_bool(v)
tn_concat_str(a_ptr,a_len,b_ptr,b_len) -> TnString
tn_to_string_i32/u32/i64/u64/f32/f64/bool/char
tn_alloc(size, align) -> void*
tn_dealloc(ptr, size, align)
tn_panic(message_ptr, len)        // abort
```
<a id="P07.4.12"></a>

Runtime is compiled once (as C or as a C-ABI library) and linked. (Rev 8: its source is defined once, in `runtime_c::GC_RUNTIME` and `runtime_c::STD_WRAPPERS`.)

### 4.8 Template interpolation formatting (frozen, rev 4)

<a id="P07.4.13"></a>

An interpolated value renders to text by its type:

| Type | Text |
|---|---|
| `string` | the string's bytes, unquoted |
| `bool` | `true` / `false` |
| `i8..i64`, `char` | signed decimal (`char` = its decimal code point) |
| `u8..u64` | unsigned decimal |
| `f32` / `f64` | `%g` through the `double` ABI |
| struct | `{ name: value, name2: value2 }` — fields in **declaration order**, `name: ` before each value, `, ` between fields; empty struct → `{}` |
| tuple | `(a, b, …)` — elements in order, `, ` between them; empty tuple → `()` |
| `Array(T,N)` | `[a, b, …]` — elements in index order, `, ` between them; empty → `[]` |
| `Slice(T)` | same as `Array(T,N)`: `[a, b, …]` over the runtime length |

- There is no padding next to `(`/`[`; there is a single space inside each
  `{`/`}` of a non-empty struct and after each `name:`. Strings render raw
  (no quoting) at every nesting depth.
<a id="P07.4.14"></a>

- Composite components recurse under these same rules, arbitrarily nested.
  A value whose components are not all stringable — class/interface
  handles, pointers, enums, `Optional`/`Result`/`Range`, vectors/SIMD
  masks, function values, and unconstrained generic parameters — has no
  textual form and is **E0313** at type check (Phase 3), not a codegen
  case. The structural recursion is depth-bounded (32): a type that
  contains itself — even through a slice — has no textual form and is
  **E0313**, which also keeps codegen expansion finite.
- Ordering is the declaration order of fields and the index order of
  elements; formatting involves no locale, hash-map iteration, or runtime
  state beyond reading the value itself.
- **Both backends must emit byte-identical text** for every value
  (frozen shared surface with Phase 8 §5.10; enforced by differential
  `check_both` tests).

### 4.9 Print lowering (frozen, rev 5)

<a id="P07.4.15"></a>
<a id="P07.4.16"></a>

A bare `print(x)` writes `x`'s textual form to stdout with no separator or
newline. The runtime helper is selected from the argument's integer kind and
width so the text is the value's exact decimal form — unsigned for `u*`,
signed for `i*`:

| Source type | Helper | Conversion to the helper's parameter |
|---|---|---|
| `i8`, `i16`, `i32` | `tn_print_i32` | sign-extend to `i32` |
| `i64` | `tn_print_i64` | identity |
| `u8`, `u16`, `u32`, `u64` | `tn_print_u64` | zero-extend to `uint64_t` |
| `f32`, `f64` | `tn_print_f64` | promote `f32` to `double` |
| `bool` | `tn_print_bool` | `uint8_t` 0/1 |
| `string` | `tn_print_str` | pointer + length |

- Every integer kind the language has (`i8`–`i64`, `u8`–`u64`) prints its full
  value: no operand is narrowed to 32 bits, and unsigned operands never print
  as signed. `tn_print_u64` (`printf("%llu", …)`) is the only unsigned print
  helper; narrower unsigned widths zero-extend to it.
- This is the **same shared surface** as template interpolation (§4.8) for
  scalar integers, floats, `bool`, and `string`: both produce byte-identical
  text, enforced by differential `check_both` tests.

---

## 5. Algorithm

<a id="P07.5.1"></a>
<a id="P07.5.2"></a>
<a id="P07.5.3"></a>

```text
for each MIR body (sorted by DefId for determinism):
    write function signature from FnSig
    write C locals
    write entry, then blocks in RPO with labels
    emit statements in order
    emit terminator
emit runtime prototypes
write main() that calls the language entry point
invoke clang -std=c11 -O0 -o output generated.c runtime.<obj>
```

---

## 6. Invariants

<a id="P07.6.1"></a>

1. MIR → C is total and deterministic.
<a id="P07.6.2"></a>

2. No semantic decision is made in this backend (storage/access/ownership must already be decided in MIR).
3. Generated C compiles warning-clean.
4. C and LLVM backends have identical observable behavior.
<a id="P07.6.5"></a>

5. `Move` never leaves a usable moved-from value at the C level (guaranteed by MIR).

---

## 7. Diagnostics

<a id="P07.7.1"></a>
<a id="P07.7.2"></a>

| Code | Meaning |
|---|---|
| E0701 | unmapped MIR construct (internal, should be impossible) |
| E9002 | C backend ICE |

A compiler bug here is an ICE; user errors are impossible because MIR is already valid.

---

## 8. Test plan

<a id="P07.8.1"></a>

| Category | Cases |
|---|---|
| run-pass | design §2 `User`/`greet`; arithmetic; branches; `while`; `for...of`; strings; structs |
| run-pass | template interpolation of primitives, structs, tuples, arrays/slices (nested, mixed scalar/composite — §4.8) |
| codegen-check | generated C compiles warning-clean |
| differential | C vs interpreter/expected stdout for the full run-pass corpus |
| unit | place projection mapping; enum/optional layout |

---

## 9. Acceptance (DoD)

<a id="P07.9.1"></a>

1. The first executable is produced by the C backend and runs correctly.
<a id="P07.9.2"></a>

2. All run-pass tests pass under the C backend.
<a id="P07.9.3"></a>

3. Generated C is warning-clean.
<a id="P07.9.4"></a>

4. Differential tests match the reference output.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| C UB masking real issues | Fixed flags, sanitizers in debug CI (ASan/UBSan where available). |
| ABI divergence from LLVM | Frozen ABI rules shared with Phase 8; differential tests. |
| Layout mismatches | Single layout function shared by backends (Phase 22 generalizes). |

---

## 11. Frozen decisions

1. Only MIR → C; never AST/HIR → C.
2. Total, deterministic mapping.
3. Shared ABI/value rules with the LLVM backend.
4. Runtime API names and signatures.
5. `Move` is a plain assignment at the C level (no zeroing), relying on MIR correctness.
6. Template interpolation formatting surface and ordering (§4.8, rev 4),
   byte-identical with the LLVM backend.

## 12. Open decisions

- Runtime compiled as C vs compiled as a C-ABI library from another language (implementation detail; ABI frozen).
- Whether `main` is user-defined or generated (freeze: user `main` is the entry; a `tn_main` wrapper may be generated).
