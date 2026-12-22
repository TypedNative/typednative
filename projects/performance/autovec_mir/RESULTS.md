# MIR auto-vectorization evidence

Commands (from the repository root):

```powershell
python projects/performance/autovec_mir/run.py --generate
python projects/performance/autovec_mir/run.py --self-test
python projects/performance/autovec_mir/run.py --prepare-only
python projects/performance/autovec_mir/cache_parity.py
# Only after the owner signals serial timings may start:
python projects/performance/autovec_mir/run.py --skip-build --timings-coordinated
python projects/performance/autovec_mir/report.py
```

Raw output: `projects\performance\autovec_mir\target\final`.

Compiler identities:

- baseline: `reports\autovec\tn.exe`, SHA256 `af884ef2592c52ceb69dfd9983ba71b4bbeb76f2acd882a239cf061665ff0f61`.
- candidate: `reports\autovec-implementation\tn-final.exe`, SHA256 `8d0c046774ce6c97864b165501b33bd06d9f76e23ca0ce22d449c5f7e073ddce`.

Functional validation: **72 executions**, **1644 kernel checks**, **317208 field comparisons** across baseline/candidate, generic O0/O2/native O2, GC/no-GC. Shifted-dependency, integer and dynamic-view assertions also run in each small-size execution.

Sum-preserving wrong-field control: rejected, exit `3221226505`; `native field mismatch: 2 != 1`.

Candidate emitted metadata requires one enabled inner loop in each measured function and no enabled loops in all three Skip controls. Checked in **6 candidate builds**.

| Build | Kernel | Vector fadd | Vector fmul | Scalar barriers |
|---|---|---:|---:|---:|
| generic_O2_gc_baseline | constant_4096 | 0 | 0 | 2 |
| generic_O2_gc_baseline | length_4096 | 0 | 0 | 2 |
| generic_O2_gc_candidate | constant_4096 | 4 | 4 | 2 |
| generic_O2_gc_candidate | length_4096 | 4 | 4 | 2 |
| generic_O2_nogc_baseline | constant_4096 | 0 | 0 | 2 |
| generic_O2_nogc_baseline | length_4096 | 0 | 0 | 2 |
| generic_O2_nogc_candidate | constant_4096 | 4 | 4 | 2 |
| generic_O2_nogc_candidate | length_4096 | 4 | 4 | 2 |
| native_O2_gc_baseline | constant_4096 | 0 | 0 | 2 |
| native_O2_gc_baseline | length_4096 | 0 | 0 | 2 |
| native_O2_gc_candidate | constant_4096 | 16 | 16 | 2 |
| native_O2_gc_candidate | length_4096 | 16 | 16 | 2 |
| native_O2_nogc_baseline | constant_4096 | 0 | 0 | 2 |
| native_O2_nogc_baseline | length_4096 | 0 | 0 | 2 |
| native_O2_nogc_candidate | constant_4096 | 16 | 16 | 2 |
| native_O2_nogc_candidate | length_4096 | 16 | 16 | 2 |

**256 stock timing samples**; 16 balanced repetitions per compiler/profile/mode, 2000 outer repetitions per timed kernel.

| Profile | Memory | Bound | Baseline median ms | Candidate median ms | Speedup |
|---|---|---|---:|---:|---:|
| generic | gc | constant | 2.0077 | 0.5019 | 4.000x |
| generic | gc | length | 2.0490 | 0.5151 | 3.977x |
| generic | nogc | constant | 2.1806 | 0.5073 | 4.298x |
| generic | nogc | length | 2.0284 | 0.5003 | 4.054x |
| native | gc | constant | 2.1884 | 0.3897 | 5.616x |
| native | gc | length | 2.3066 | 0.3688 | 6.254x |
| native | nogc | constant | 2.0377 | 0.4975 | 4.096x |
| native | nogc | length | 2.2329 | 0.3984 | 5.605x |

Independent no-emit cache evidence: `projects\performance\autovec_mir\target\cache_parity\run_hec6k89p\results.json`.

- gc: fresh miss / second hit; identical executable SHA256 `fdcef87b672587a417ca54445bef657f92dd2c564d5d6f9d54387d70005cc121` and all 27 kernel results. Separate incremental directory and memory-mode key.
- nogc: fresh miss / second hit; identical executable SHA256 `082b4b36bed02436ab10d86ae88e2b9d8ec9691c2057da65d5de05c0bc3a7cb2` and all 27 kernel results. Separate incremental directory and memory-mode key.

Cache parity adds 4 functional executions, 108 kernel checks and 8040 field comparisons. Commands, environments and miss/hit logs are retained in its results JSON and per-build logs.

Timed samples alone performed **2097152** post-timing field comparisons. Warmups performed 32 additional kernel checks and 262144 field comparisons, outside the sample count.

Scope: the specified exact finite f32 workload only; no reduction, general alias, dynamic-view, exceptional-FP or application-wide claim. No production source, normative specification or Git commit is changed by this harness. Full compiler gates belong to the owner.
