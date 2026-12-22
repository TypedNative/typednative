# Owner return copies: approved investigation

Status: research spike, not normative I4 stage2 implementation.
User authorization: 2026-11-26, proceed with the four-step return-copy experiment.

Goal: determine whether existing LLVM O2 leaves important owner return copies
before proposing an internal caller-destination convention. Use immutable
candidate-selected.exe (SHA25697fb0159...) from committed storage integration.
Keep unrelated pending compiler/runtime/allocator work outside the experiment.

- [x] Generate five concrete owner layouts (48,128,512,4096,16384 bytes), an Array<u64>
  payload and numeric inline padding. Compare factory, equivalent inline caller
  construction and fresh caller owner + payload-fill helper. Same data and lifecycle.
- [x] Inspect raw/optimized IR and assembly. Compile normal production stock and
  separate diagnostic noinline factory/fill versions; never call noinline an ABI fix.
- [x] Validate every field, independent live results, boundaries, GC rooting and
  no-GC release budgets; use checksum-preserving negative controls. Separate counters
  and timing. Pin all inputs/outputs; measure only after compilation/validation ends.
- [x] Run balanced paired GC/no-GC batches and retain all unfavorable observations.
  Decide from residual copies AND measured cost. Stage2 requires separate normative
  design/revision/cache/Drop proof before production implementation.

Main risks: inline caller and fill are source alternatives, not a one-instruction
copy ablation; differing allocation/root/loop/layout behavior must be reported.
Observe original and diagnostic code separately. Tiny/bulk cases do not establish
ECS benefit or a cross-language ranking. Existing public/raw-pointer/capture/loan
fences,64KiB bound, Drop points and ABI stay unchanged.

Files: owner_copies/run.py orchestration/generation, support.c field oracle;
README.md commands, RESULTS.md evidence/decision. Reuse owner_isolation clock,
command/hash utilities; raw evidence in owner_copies/target/<fresh-run>.

Result: projects/performance/owner_copies/RESULTS.md. Production stage2 remains deferred; only fixture-scoped IR prototypes are implemented. Destination-aware POD construction is promising; ABI-only small-owner regression retained.
