# Bounds checks through scalar call effects

Compare pinned compiler25004d88 (baseline) with f1c37abe (candidate) using
unchanged TypedNative sources, no I4 experiment. This is a compiler study;
there is no ECS algorithm, allocator or library implementation change.

`run.py` builds24 binaries: adjacent reads, transitive scalar calls, opaque-call
control; O0/O2; GC/noGC; old/new compiler. The first two families remove one of
two repeated read checks inside the timed loop; the store check remains. One
additional audit-loop read check is outside timing. Raw module counts4->3;
opaque control4->4. The input array is a stack fixed array,1024 usize elements.
All1024 results are checked against an independent C oracle after timing, for
rounds1/17/128. A mutation at the oracle boundary must reject (exit73). This
negative validates the checker, not a mutation of the compiler-generated array.

Timing performs128 passes; eight alternating ABBA/BAAB blocks for each of12
groups,384 observations. It does not enable allocator counters. Input hashes
cover scripts, C source/object, both compilers, all TypedNative sources, raw LLVM
and binaries. No data is silently replaced: use a fresh target directory.

```powershell
python projects/performance/bounds_effects/run.py build --out projects/performance/bounds_effects/target/new-run
python projects/performance/bounds_effects/run.py measure --out projects/performance/bounds_effects/target/new-run
```

The measure stage requires final nextest/corpus/ledger exit0 records. Build
requires the pinned compilers at reports/owner-i4/tn-final.exe and
reports/bounds-effects/tn-final.exe, plus clang/Windows native tools. The C
clock uses QPC with cached timing configuration; field audits are outside the
window. Separate processes and short optimized windows still admit noise.

`compile_time.py` compares frontend+MIR+LLVM emission (`check --emit-llvm
--emit-mir`), with small and unchanged ECS inputs,64 balanced observations.
It excludes clang/linking, includes startup/stdout capture and writes logs only
after each timed subprocess completes. It requires a quiet host and the same
final gates. Its fresh directory is target/compile1.

Raw final2 is the corrected native benchmark preparation. Initial final1
incorrectly expected optimization while exporting address_of(xs) to its oracle;
the pass intentionally excludes such exposed locals. Final2 audits scalar
values, preserving the intended unexposed-header family. Compiler bytes were
unchanged. Neither preparation attempt supplied timing samples.

See RESULTS.md for completed measurements and limitations.


Final policy: shared effect-summary fixes are active. Enable only the bounded
check analysis with `TN_EXPERIMENTAL_BOUNDS_CHECKS=1`; the native program cache
contains the bcev1 mode. `delivery_parity.py` checks24 final emitted modules and
native field oracles against the measured inputs; it records PE image variation.
`delivery_compile.py` measures the final default against the baseline;
`isolated_compile.py` compares the same delivery compiler off/on. Each preserves
a fresh fixed output directory and pins its own source/inputs. See RESULTS.md
for the measured cost and the reason the pass stays opt-in.
