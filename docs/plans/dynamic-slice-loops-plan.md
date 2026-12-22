# Guarded dynamic slice LLVM implementation

2026-11-27, authorized continuation of optimization3, existing worktree.
Phase34rev9; first contract/changelog, then RED tests, shared counted-shape proof,
final-MIR runtime plan, versioned opt-in LLVM guarded copy, native functional/
trap/alias/header/zero/overflow controls, full gates and serial same-compiler
O2 stock comparison. No application/ECS algorithm change or commit.

Keep the original loop and its unconditional verdict. Fast copies alone receive
permission; guards are pure predicates and fallback retains errors/partial state.
Start with usize0..n step1, f32/f64 Slice accesses and pointwise arithmetic;
exclude reductions, calls, raw/capture/resource operations and nested/conditional
cycles. Guard counts and pointer byte ranges with overflow checks; protect all
physical headers from destination payloads. Empty loops skip guard header reads.
Do not make noalias, wider alignment or fast-math promises. Inspect actual LLVM
vectors rather than treating a hint as evidence. Measure short/empty controls
and retain unfavorable outcomes; no default promotion without demonstrated gain.
