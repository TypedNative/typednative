# Dynamic Slice loop versioning

Compiler experiment for Phase34rev9. Enable with
`TN_EXPERIMENTAL_DYNAMIC_LOOPS=1`; default off. LLVM x86_64 executables only;
debug/shared/other targets keep the original path. No ECS algorithm changes.

The first family uses Slice<f32/f64> parameters, a stable usize count parameter,
zero start/unit stride and same-index pointwise arithmetic. The runtime guard
checks lengths, overflow-safe byte ranges, writable overlap, physical sequence
headers, bound and induction storage. False goes to the original checked scalar
loop; true uses an immutable header/count snapshot in a separate LLVM loop.
There is no new public ABI, noalias promise, alignment or fast-math permission.

`run.py` prepares immutable compiler/source/C helper/native/IR hashes and performs
independent full-field checks before measurement. C malloc supplies stable raw
buffers to valid trusted slices in both memory modes; this measures loop code,
not the TN allocator or GC allocation throughput. Both input arrays, including
untouched tails/canaries, are audited after every stock run. A compensating
mutation proves that a checksum alone cannot satisfy the oracle.

The timed interval contains repeated TN kernel calls plus the same opaque C
barrier in both arms. Buffer setup, environment reads, cached clock frequency,
reference computation, allocation/free and validation are outside the interval.
There are no diagnostic route calls in the timed IR. The C reference is compiled
with `-ffp-contract=off` and uses the same per-element arithmetic sequence.

Workloads include empty, one-element, short/tail, 4097 and 262145 elements, plus
forward overlap as a scalar fallback control; f32/f64 and GC/noGC. Each pair
uses eight alternating ABBA/BAAB blocks (32 samples), with separate warm-ups.
Retain all ratios below one. Vector arithmetic is checked in optimized LLVM,
with SLP disabled during that inspection, rather than inferred from loop hints.

Run after full correctness gates and with no competing builds/tests:

```powershell
python projects/performance/dynamic_slices/run.py prepare projects/performance/dynamic_slices/target/delivery --compiler reports/dynamic-loops/tn-delivery-final.exe
python projects/performance/dynamic_slices/run.py measure projects/performance/dynamic_slices/target/delivery
python projects/performance/dynamic_slices/verify.py projects/performance/dynamic_slices/target/delivery
python projects/performance/dynamic_slices/compile_final.py
python projects/performance/dynamic_slices/compile_enabled.py
python projects/performance/dynamic_slices/verify_compile.py
```

The compiler-emission scripts compare the previous immutable compiler and the new compiler
with the experiment disabled, using the same small and imported ECS sources.
It times CLI frontend/MIR/LLVM emission without linking and records every output
hash and balanced observation. Native results do not imply an ECS speedup.

Correctness regressions live in `crates/driver/tests/dynamic_loops.rs`, including
O0/O2, both memory modes, overlap directions, exact self-overlap, inplace access,
partial writes on failed bounds, physical header alias, hidden place writes,
multiple loops, cache separation, profile exclusion and actual vector IR.
Diagnostic IR-only tests observe fallback routes and evaluate overflow predicates
without accessing fictitious payload addresses; these are not stock benchmarks.

Initial measurements under `target/final1` and `target/compile_default` remain
immutable. Final stock measurements use `target/delivery`, final compiler cost
uses `target/compile_final`, and same-final-compiler flag0/1 emission cost uses
`target/compile_enabled`. Each CLI cohort contains64 observations. The latest
full-suite validation had one existing load-sensitive C process-test failure;
the unchanged entire process binary replay passed2/2. See the delivery record;
do not read the earlier initial2370-test success as a clean final2371-test pass.
