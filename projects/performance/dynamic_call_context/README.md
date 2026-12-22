# Caller-context dynamic-loop performance

Compiler change: selected bounded single-loop functions receive a private checked
scalar copy only for exact direct calls proven usize0..=1 in final MIR. Constants,
copy chains and appropriate n<=1/n<2 branch edges are supported. Unknown/larger/
indirect calls retain the original symbol and guards. No universal timing cutoff.

`delivery.py` pins the final compiler and wraps the frozen preparation/measurement
scripts. `run.py` supplies same-source native f32/f64 GC/noGC kernels, independent
whole-buffer/tail oracles and mutation controls. `ecs.py` uses the existing real
ECS unchanged, with global feature0/1. `cli.py` measures complete check/MIR/LLVM
emission, including callers with64/256 branches and128 scalar copies. `verify.py`
independently checks inputs, hashes, raw native logs, complete balanced timing
orders, medians, block ranges and linked .text identity. Its ECS alpha check uses
an independent bijection over nominal type names and compares every declaration;
equal-layout instances are never merged.

Outputs use fresh directories and never overwrite earlier cohorts. The failed
initial source filename and strict raw-ECS comparison attempts are retained.
`v2` and `ecs2` are first-pin6a421 preparation; final evidence is `delivery_native`,
`delivery_ecs`, `delivery_cli`. The literal-zero and unknown-count native controls,
and all ECS controls, have identical linked .text across compiler pins. Raw ECS
modules can differ only by bijective private type-name/declaration ordering.

Example verification from the repository root:

```powershell
python projects/performance/dynamic_call_context/verify.py projects/performance/dynamic_call_context/target/delivery_native
python projects/performance/dynamic_call_context/verify.py projects/performance/dynamic_call_context/target/delivery_ecs --ecs
python projects/performance/dynamic_call_context/verify.py projects/performance/dynamic_call_context/target/delivery_cli --cli
```

Native timing must run serially after build/test/probe activity has stopped.
Do not modify frozen scripts or inputs after preparation; use a new campaign for
changes. `/projects` and `/reports` are ignored local artifacts by repository
policy. The versionable delivery is `docs/status/dynamic-call-context-delivery.md`.
See RESULTS.md for final numbers, including losses and control variation.
