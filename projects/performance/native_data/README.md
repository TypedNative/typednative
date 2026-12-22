# Native vec/mat/SIMD performance research

See [RESULTS.md](RESULTS.md) for measurements and ranked optimization candidates,
and [PLAN.md](PLAN.md) for scope. No compiler/runtime change is implemented here.

Follow-up: [auto-vectorization analysis](../autovec/RESULTS.md) adds alias/trap
experiments and records A34-15, a strict reduction defect in the original compiler.
It does not change the finite pointwise measurements preserved by this study.

`bench.tn`, `bench.c` and `bench.rs` implement matched workloads. `support.c`
reuses the parent clock/opaque barrier. C/Rust use x86 intrinsics, including
unsafe Rust accesses within manually bounded loops; TN uses its checked APIs.
All comparisons keep strict FP and explicit layout distinctions.

Build the driver, preserve the executable as `reports/native-data/tn.exe`, then
run `run.py`, `returns_probe.py`, `bounds_probe.py`, `verify_large_counts.py` and
`report.py`, in order. `run.py --verify-only` checks O0/O2 and lane boundaries;
`run.py --skip-build` requires identical source/compiler/binary hashes.
The bounds experiment extracts the unchanged runtime from
`target/final-gates/debug/deps/libcodegen_llvm*.rlib`.

Setup/audit are outside timing; stock and allocation-counter executables are
separate. Failed preliminary attempts are retained in `reports/native-data`.
The old performance documentation normalized during commit has only newline/EOF
format changes; its historical binary/source fingerprints describe the measured
pre-normalization files. This investigation records fresh fingerprints.

`target/` and logs contain generated binaries and raw runs and remain ignored.
No dependency installation is needed. This suite is Windows/x86-64 focused;
portability and broader IEEE stress cases are follow-up work, not claimed here.
