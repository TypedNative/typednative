# Production MIR auto-vectorization harness

This is an actual TypedNative workload, compiled unchanged by the baseline and
candidate. It does not replace the TN kernel with C or patched LLVM. No Cargo
commands are issued. All source, scripts and reports for this harness live here;
raw products and compiler caches live in ignored `target/`.

`bench.tn` is generated deterministically by `run.py --generate`. The two measured
kernels have fresh, local `[f32; 4096]` source/destination arrays initialized by
ArrayRepeat; zero-based `usize` induction; a constant or fixed-array `.len()`
bound; and only pointwise strict float multiplication/addition inside the inner
loop. The source is initialized with index-dependent exact binary fractions.
Array constructors dominate the inner preheader and neither root escapes before
the measured loop. No scalar calls occur inside that loop.

Each outer repetition obtains a scalar `core.mem.black_box` seed before entering
the inner loop. `dst[i] += a[i] * seed` carries every repetition into the final
output without a dependence between distinct inner iterations. No array is
passed through black_box. Seed values alternate 1 and 2; the default 2000
repetitions keep every intermediate exactly representable in f32. Setup is
outside the native monotonic-clock interval. Process startup, printing and full
output consumption are outside timing. Both arrays' every field is checked by
the existing separately compiled `native_data/support.c::native_audit`; a Python
integer-units oracle independently checks the emitted checksum. Every measured
sample performs the same full-field validation.

Functional coverage includes lengths 0, 1, 3, 7, 8, 9, 17, 33 and 257 with 0, 1,
2, 3 and 7 outer repetitions, plus length 4096 with 3 repetitions. A copy-only
fixture covers the same small sizes. Shifted same-array dependence, integer
arithmetic and a dynamic mutable slice are separately checked and must have
only disabled loop-vectorization metadata in candidate IR. Each measured
candidate function must have exactly one enabled loop. A TypedNative negative
control adds one to one output field and subtracts one from another, preserving
the sum; the full-field checker must abort.

The build matrix is baseline/candidate, GC/no-GC, generic O0/O2 and native O2.
Optimized IR inspection uses clang O2 with `-ffp-contract=off` and
`-fno-slp-vectorize`, matching `link::build_llvm_kind`. Symbol names are recovered
from emitted debug metadata, including the baseline's numeric linkage names.
The final timing stage requires actual vector fadd and fmul in both candidate
measured functions, their absence in baseline, and surviving scalar black_box
calls. Emitted MIR loop dumps, raw IR, optimized IR, commands' output, hashes,
verification records and timing samples are retained.

Run from the repository root:

```powershell
python projects/performance/autovec_mir/run.py --generate
python projects/performance/autovec_mir/run.py --self-test
python projects/performance/autovec_mir/run.py --prepare-only
python projects/performance/autovec_mir/cache_parity.py
# Only AFTER the owner signals the full gates have ended:
python projects/performance/autovec_mir/run.py --skip-build --timings-coordinated
python projects/performance/autovec_mir/report.py
```

The only permitted candidate is `reports/autovec-implementation/tn-final.exe`.
The baseline defaults to `reports/autovec/tn.exe`. Manifest hashes cover both
compilers, harness inputs, support inputs, executables and inspected IR. Reuse
fails if these change. Compiler hashes are checked again after functional
verification and after timings. Independent build, incremental and runtime
caches are rooted beneath the selected output directory.

Timing is serial: two warmups, then 16 repetitions per compiler/profile/memory
mode, alternating AB/BA launch order. Each launch times both canonical kernels,
yielding 256 stock kernel timing samples (warmups separate). Reported values are
in-process nanoseconds, summarized by median/min/max and median speedup. The
explicit coordination flag is required; prepare-only never runs this workload
at the timing repetition count.

`cache_parity.py` separately builds the same candidate source at generic O2
without either emit flag. Each memory mode has a fresh incremental directory;
the first and second invocations use identical flags and the same output path.
`TN_INCR_LOG=1` logs the miss/hit path. It retains both executable copies,
compares their SHA256 and complete functional results excluding incidental clock
readings, and saves the compiler/source identities and commands. This is a
functional check only, not a performance run.

Limitations: this proves and measures the specified bounded f32 shape only.
It does not establish dynamic-view vectorization, general alias legality,
reductions, NaN/signed-zero behavior, or a whole-application speedup. The short
functional-run clock readings are validation artifacts, not benchmark results.
The fixture `bench.tn` is a generated measurement artifact kept ignored, with
its exact measured hash retained in the manifest. The versioned deterministic
`run.py --generate` reproduces those bytes. No Git commit is made by this harness.
