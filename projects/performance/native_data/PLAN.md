# Native-data optimization investigation

2026-11-26; user requested a commit of the completed work and further measured
optimization research, including native vec/mat/SIMD and C/Rust comparisons.
Baseline commit: be60071d. This is executable research, not a compiler change.

Questions: do native types produce efficient instructions, does strict ordered
reduction limit throughput, do matrix lowering and vector return placement add
avoidable work, and how do checked slices compare to explicit SIMD?

Cases: vec4 AXPY, padded vec3 AXPY, ordered vec4 dot, mat4 transform, explicit
SIMD4/8 AXPY with scalar tails, scalar slice AXPY, packed XYZ, equivalent explicit
column math, and a vec4 factory return. Match layouts and work across languages.
Use generic O2 and native-CPU O2; strict FP/no FMA contraction throughout.

Allocation/setup, complete field validation and checksum happen outside timing.
Run empty/lane-boundary sizes at O0/O2; independent Python oracle; a checksum-
preserving corruption control must fail. Randomize fresh-process measurements;
separate stock timings from allocation-counter builds. Inspect LLVM IR/assembly
before attributing an effect. GC/no-GC must produce identical values. Preserve
old failed runs, record current source/compiler/binary hashes and limitations.

No new dependency, intrinsic API, semantic relaxation or production optimization
is authorized by this probe. Propose any compiler change separately against its
phase specification and measured evidence. I3 and owner return slots remain
separate from this investigation.
