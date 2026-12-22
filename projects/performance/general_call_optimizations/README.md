# General compiler effects, checks and helper loops

Before/after compiler study for the approved2→1→3 queue. Both compilers receive
the same TN programs. This does not compare different application implementations
or rank TypedNative against C/Rust. C is an independent field oracle.

- `rw`: read/modify/store with bounds reuse enabled.
- `views`: repeated reads across transitive read-only view helpers, bounds enabled.
- `static`: independent fixed arrays and float helpers, ordinary typed gate.
- `dynamic`: unknown Slice origins and helpers, guarded dynamic experiment enabled;
  includes0/1/17/4097 elements and forward overlap.

Sources use f32/f64, nonuniform inputs and tails. Preparation builds both pins in
O0/O2, GC/noGC, audits every field, and rejects deliberate balanced mutations.
Preparation makes64 builds,272 positive executions and64 negative controls.
Timers are disabled during preparation. The C reference and audit run after the
timed region. Static initialization uses opaque scalar seed calls without exposing
array addresses; the target vector loop must remain live in optimized LLVM.

Timing uses only the prepared O2 executables, eight balanced ABBA/BAAB blocks,
1024 checked native observations. CLI cost is a separate192-observation cohort
with12 warmups, using six general cases and exact LLVM-identity controls. Compiler
pins are debug builds; emitted application binaries are O2. CLI numbers do not
describe release-built compiler throughput.

```powershell
python projects/performance/general_call_optimizations/run.py prepare <fresh-output>
python projects/performance/general_call_optimizations/run.py measure <same-output>
python projects/performance/general_call_optimizations/cli.py prepare <fresh-cli-output>
python projects/performance/general_call_optimizations/cli.py measure <same-cli-output>
```

Run preparation and timings separately; do not time while running builds, test
suites, ledger probes or another benchmark. Output directories cannot be reused
for a second cohort. Manifests freeze compiler/source/oracle/object hashes; logs,
exit codes, fields, observations and medians are retained. Original failed probes
and controls stay in the reports directory.

Final-field equality alone does not prove repetition counts: some transforms
overwrite the same values or converge. Inspect the optimized loop CFG as well.
Raw whole-executable packed instruction counts are insufficient because runtime
and oracle code also contain packed arithmetic. No fresh-origin proof is inferred
for raw views; no guard is pruned based on a benchmark setup.

See [results](RESULTS.md) and [delivery](../../../docs/status/effects-bounds-loops-delivery.md).
