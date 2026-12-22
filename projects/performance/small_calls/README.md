# Bounded small-call internalization

Same-source stock compiler comparison. No application or ECS source changes.
The baseline/candidate are immutable debug-compiler pins in
`reports/call-specialization/tn-baseline.exe` and `tn-candidate.exe`.

## Cases and expected admission

| Case | Scalar type | Calls/eligible helpers |
|---|---|---|
| small_f32 | f32 | One affine leaf, one call site: one eligible helper |
| chain_f64 | f64 | Sixteen distinct affine leaves called sequentially: sixteen eligible helpers |
| bits_u64 | u64 | Eight distinct XOR/shift leaves called sequentially: eight eligible helpers |
| repeated | f32 | One leaf called at two sites: rejected, unchanged control |
| nohelper | f32 | Inline arithmetic only: unchanged control |

The sequences are **not transitive helper call chains**: every leaf meets the
32-local/four-acyclic-block/16-Assign limits. There are no TypedNative clones,
forced inline hints, fast-math attributes, or resource/foreign calls in helpers.
Functions use direct Internal scalar calls. Ordinary external definitions may
already inline under O2; the first expected benefit is removal of their unused
residual bodies. No runtime speedup is assumed.

## Independent oracle and clock boundaries

The separately compiled C oracle allocates opaque input/output buffers before
the clock, exposes pointers and opaque `n`/round counts through foreign getters,
and counts an observable round barrier. The TypedNative loop overwrites all `n`
outputs each round. After the clock, C checks **every input and output field**,
including both untouched trailing elements: `2*(n+2)` comparisons per execution.
The C oracle derives float answers from independent scalar formulas and u64
answers from unsigned XOR/shifts. Seeds/coefficient values are small dyadic
numbers; no tolerance hides a mismatched field. Both languages use strict FP,
with contraction disabled. Integer calculations avoid signed overflow.

Every prepared binary runs `n=0,1,17,257`, three rounds, forced GC threshold 1.
One additional run corrupts the first two output fields with balanced +1/-1;
the complete field oracle must reject it with exit 75 and `field mismatch 1`.
The round count must equal the requested count (exit 76 otherwise).
Final fields alone cannot establish every round's arithmetic: overwrites are
idempotent. Optimized CFG checks therefore require timed loops controlled by
both opaque bounds, repeated work, and the retained barrier between the clocks.

## Frozen artifacts

Preparation creates a fresh directory and refuses overwriting. It records input
hashes (runners, README, oracle, generated sources, object, compiler pins), command
lines, executable/raw LLVM/optimized LLVM hashes, helper linkage counts, optimized
helper retention, PE `.text` virtual/raw sizes and hashes, and CFG evidence.
Every subprocess has a combined output log and actual `.exit` marker. Optimized
inspection uses production flags: `clang -O2 -ffp-contract=off
-fno-slp-vectorize -S -emit-llvm`; no custom CPU. Both O2 controls must have exact
old/new `.text` equality within each GC mode. Windows PE padding makes raw sizes
coarser than virtual sizes; retain both. Save CLI stdout/stderr hashes separately.

## Commands (run serially)

From the repository root, prepare only after both pins exist:

```powershell
python projects/performance/small_calls/run.py prepare projects/performance/small_calls/target/first
python projects/performance/small_calls/cli.py prepare projects/performance/small_calls/target/cli
```

This prepares 40 stock builds (5 cases x O0/O2 x GC/noGC x old/new), 160 positive
executions and 40 balanced corruption controls, plus 20 optimized inspections.
Preparation sets `B_TIMING=0`; no timing samples are collected.

**Measure only after all gates/preparation/audits are complete and the coordinator releases timing.**
Then run native and CLI cohorts separately, without concurrent gates or audits:

```powershell
python projects/performance/small_calls/run.py measure projects/performance/small_calls/target/first
python projects/performance/small_calls/cli.py measure projects/performance/small_calls/target/cli
```

Native: opaque n=4097, rounds=32; ten O2 case/memory groups, eight ABBA/BAAB
blocks, 32 observations each (320 total). Full field audits remain after the
clock; no allocation counters are added. CLI: five same-source cases, two warmups
and 32 observations each (160 samples plus ten warmups). The CLI measures debug
compiler `check -O2 --emit-mir --emit-llvm` process cost, not a release compiler.
Ratios are old/new median elapsed time; block favorability counts ratios >1.
Retain unfavorable results. Code-identical controls are A/A observations.

Only scripts/oracle execution logs prefixed `bench-*` belong under
`reports/call-specialization/`; cohort artifacts belong under this directory's
fresh `target/` destinations. Do not overwrite or re-time a frozen cohort.
