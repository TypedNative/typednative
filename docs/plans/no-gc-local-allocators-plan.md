# Local no-GC Allocators Implementation Plan

User approval: 2026-11-26, proceed with the preceding ordered allocator proposal.
Goal: native remap plus two local capabilities, retaining provenance and Drop.
Spec: Phase 50 rev112 section5.12; Phase18 section13; Phase20 section13.
No commit/merge, no pool/mimalloc until measurements justify them.

- [x] Baseline pin, recorded ledger/audit and relevant tests.
- [x] System remap RED/GREEN: invariant malloc payload offset at align<=pointer
  alignment, preserved allocation on failure/overflow, over-aligned fallback,
  bytes preserved across zero/grow/shrink, logical counter balance unchanged.
- [x] FixedBufferAllocator RED/GREEN: trusted from_raw_parts(Ptr<u8>,usize),
  inline state [usize;4] (base,capacity,used,live); allocate/deallocate implement
  Allocator, reset()->bool refuses live blocks, used/reserved/live counters;
  no backend heap fallback, no ThreadSafe claim; Drop aborts if blocks remain.
- [x] ArenaAllocator RED/GREEN: new(chunk_size:usize), inline state [usize;5]
  (head,current,chunk_size,live,reserved); system chunks, no per-allocation
  malloc, reset(retain_bytes:usize)->bool refuses live blocks and limits retained
  payload capacity; Drop releases chunks only after every logical free.
- [x] Both: zero size uses non-null dangling pointer and no live reservation;
  valid Layout/power-of-two align/overflow, explicit trusted raw contracts,
  matching capability and exact layout, plain Allocator only. Fallible OOM,
  invalid layout refusal, no implicit element destruction in raw allocators.
- [x] Driver O0/O2 GC/noGC: Array with_allocator, every field preserved, OOM,
  reset/refusal/reuse, destruction and no ThreadSafe/global/copy acceptance.
- [x] Actual stock timing and separate counters: growth and repeated scratch
  cycles, reserved/live bytes, compare unchanged baseline; no speculative gains.
- [x] Full applicable build/check/clippy/fmt/nextest/doctests/C/corpus gates;
  current pinned ledger+audit record, checker sync, independent review, delivery.

Files: runtime-c/src/lib.rs system remap and include_str scratch allocator
helpers; runtime-c/src/local_allocators.c; resolve/src/stdlib.rs registrations
and new alloc.scratch embedded source; tests/no_gc and runtime/driver integration;
Phase50/changelog/status/index/roadmap/manual and delivery report. Existing
uncommitted optimization work is preserved. State ABI has explicit native-layout
assertions; no differential against frozen C backend.


Measured policy correction: initial unconditional small-alignment native remap
regresses the N32/N512 growth cases despite functional success. Retain the old
copying path below32768 bytes; verify native alignment/size guard boundaries,
then rebuild/pin and rerun complete gates and matched intermediate growth sizes.
Initial e0f66ff4 evidence and final3 directory are immutable, not final policy.


Progress: all planned deliveries complete. Initial unconditional native remap was
rejected after measured small-buffer regressions. The final32-KiB policy pin
3a7f6206 passes full2305/2305 (702.727s), corpus2297/2297, all applicable gates,
current ledger OPEN2/DRIFT0/REGRESSION0/ok208, status/audit and final whitespace.
Final960 stock samples,70 functional checks,14 field-mutation controls and21
counted lifecycles are independently verified with41 artifact hashes, oracle/
ABBA/recomputed median checks and balanced no-GC lifecycles. Initial final3 and
threshold-preliminary evidence remains immutable; final evidence is threshold-final.
Small negative observations and control variation are explicit in the delivery.
No further production edits, trials, commit or merge.
