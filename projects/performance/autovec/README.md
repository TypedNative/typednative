# Auto-vectorization continuation

[RESULTS.md](RESULTS.md) contains measurements and observed alias paths.
[APPLICATION.md](APPLICATION.md) proposes the bounded production steps.
[PLAN.md](PLAN.md) records scope. No production compiler change is shipped here.

The current compiler has a confirmed strict-f32 reduction defect (A34-15).
The ledger probe preserves the original O0=3/O2=6 reproduction. Experimental
variants explicitly keep that reduction scalar; never interpret their passing
tests as a production fix.

`kernels.tn` provides ordinary scalar loops. `driver.c` owns buffers, independently
audits all fields and observes the prefix before diagnostic traps. `run.py` builds
the isolated LLVM variants, C reference, controls and serial randomized timings.
Independent validation processes finish before timing begins. Run it with
`--repeat 15` after building the driver into `target/final-gates` and preserving
the executable as `reports/autovec/tn.exe`.

`observe_paths.py` instruments optimized IR separately; no observer supplies
headline timing. `front_probes.py` checks legal read/read aliases and rejects an
illegal simultaneous write loan without executing it. `report.py` verifies hashes
and generates the report. Raw data/executables remain ignored in `target/`.

The prefix observer is a diagnostic aid, not a new public abort contract. The
experiments never add false noalias/parallel_accesses assumptions and never
execute an out-of-allocation access as a negative control. Mathematically wrong
packetized recurrence and eager entry abort are safe, detectable controls.
