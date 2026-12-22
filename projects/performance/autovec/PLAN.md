# Releasing more auto-vectorization: executable research

2026-11-26; baseline be60071d with the earlier native-data research preserved.
User requested continued analysis, not a production semantic change.

Study independently: (1) enabling only selected memory-loop hints, (2) making
scalar bounds checks visible to LLVM, (3) a valid-length fast path with scalar
fallback for failures. Keep SLP disabled, strict FP and LLVM alias checking.
Do not invent noalias/parallel_accesses metadata for unproven accesses.

Kernels: three-view AXPY; same-view pointwise update; same-view affine offsets
(exact in-place, disjoint, forward/backward overlap); checked scalar u32 add;
ordered f32 reduction. A C harness calls verified internal-ABI adapters for the
compiled TN kernels. It owns all backing allocations; logical lengths can be
shorter than physical storage in trap tests. No invalid memory access is run.

Validate all fields, SIMD tails, FP exceptional values/bit patterns, overlap
directions and observable prefixes before a trap. An eager entry rejection is
a negative control: it must be distinguished from the original partial-write
behavior. Performance measurements follow builds/validation in fresh processes,
with hashes and optimization remarks/assembly. Compare matched scalar C code.

Deliver a bounded Phase 34 implementation proposal tied to real root/effect,
storage, induction and codegen symbols. This research does not relax the
production gate or implement a new borrow/alias model. New normative decisions
and compiler implementation would need the repository's spec/test workflow.
