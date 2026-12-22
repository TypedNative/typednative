# Roadmap — Native Vector / Matrix / SIMD

> **Status:** planning record. The normative design is
> `docs/design/native-vector-matrix-simd.md`; the normative, implementation-grade
> specs are the phase documents `docs/plans/phase-30…34`. If this file and a
> phase document disagree, the phase document wins.

This record captures the decisions made when the vector/matrix/SIMD subsystem was
scheduled and Phase 29 (tooling) was deferred.

---

## Decisions

1. **Five phases**, mirroring the design's stages:
   - **30** — Native vectors & matrices (design stages 1–4)
   - **31** — Explicit SIMD & masks (stage 5)
   - **32** — Alignment & representation attributes (stage 6)
   - **33** — Target features & floating-point modes (stage 7 partial, §43–44, §51)
   - **34** — Auto-vectorization & advanced SIMD (stages 7–8)
2. **Compile-time dimensions** are builtin integer type arguments, special-cased
   the way `Result`/`Range` are (`TyKind::{Vector,Matrix,Simd}` carry `i64`
   lane/dimension constants). Concrete aliases `vec2/vec3/vec4`, `mat2/3/4`
   provide the design §47 fallback. General const generics are **not** required.
3. **Phase 29 is deferred**, not deleted. It keeps its number and gains a
   `Deferred` status.
4. **Attributes are a dedicated phase (32)**: lexer `@`, AST attribute fields,
   `@align(N)`, `@repr(C|packed|column_major|row_major)`, plus allocator and
   layout plumbing. Phases 30–31 use compiler-chosen alignment only.
5. The design document is normalized into `docs/design/native-vector-matrix-simd.md`
   and added to the phase-spec normative sources and conflict-resolution chain.

## Proposed diagnostic codes

| Code | Meaning |
|---|---|
| E3001 | incompatible vector dimensions |
| E3002 | incompatible matrix dimensions |
| E3003 | invalid or unsupported SIMD lane count |
| E3004 | invalid shuffle lane |
| E3201 | invalid alignment |
| E3202 | requested alignment unsupported by target/runtime |
| E3203 | SIMD representation has no stable requested ABI |

## Dependency order

```text
30 vectors/matrices ──┬─> 31 explicit SIMD ──┐
                      │                      ├─> 34 auto-vec / advanced
                      └─> 32 alignment/repr ─┴─> 33 target features / FP
32 (attributes) is orthogonal to 31 and unblocks FFI/ABI work.
34 depends on a new Loop Analysis deliverable (does not exist today).
```

## Verification gates (every phase)

- `cargo test --workspace` green; `cargo fmt --all -- --check`;
  `cargo clippy --workspace --all-targets -- -D warnings`.
- Differential codegen tests (`check_both`: C and LLVM must agree) in
  `crates/driver/tests/codegen.rs`.
- `.tn` directive tests under `tests/`; `tn test tests`.
- MIR verifier must accept every new rvalue before codegen.
