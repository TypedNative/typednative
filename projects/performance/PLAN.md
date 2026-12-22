# Implementation and validation plan

- [x] Define equivalent workloads and measurement boundaries in CONTRACT.md.
- [x] Implement common external timer, barriers, configuration and RSS support.
- [x] Implement all six groups in standalone TN/C/Rust sources; isolate the
  GC-only class graph so no-GC rejection cannot contaminate other cases.
- [x] Add an independent Python checksum oracle, boundary configurations,
  malformed-parser input and deliberately wrong-output controls.
- [x] Build O0 and O2, verify results before timing, then run randomized
  repetitions with no overlapping builds. Preserve raw outputs and metadata.
- [x] Document results, metric limits and reproducible commands locally.

Existing compiler is reused without modification. Existing ECS benchmark
reference informed the workload; this suite makes the integer sparse-set layout
and reservation policies equal across three languages. Concrete record widths
are generated into source, not implemented as a variable-width substitute.
