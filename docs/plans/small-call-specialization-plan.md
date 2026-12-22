# Bounded small-call specialization implementation plan

> Execute inline with executing-plans and TDD; final independent code/artifact review. No new commit requested.

**Goal:** user item6: expose small calls to LLVM interprocedural constant
propagation and inlining without uncontrolled cloning/code growth.

**Spec:** Phase29rev9 §5.6; Phase08 §5.8/5.11, Phase49 linkage, Phase53 thunks,
Phase33 strict FP; ENGINEERING and DESIGN §2–3.

**Ruling:** tiny helpers already inline under O2. Begin with single-use internal
linkage, not forced inlining or TypedNative clones. Its first benefit may be
code-size reduction; no native throughput gain assumed. Three IR probes retain
the original unused external body; internal linkage lets LLVM remove it. A
larger repeated-call loop may outline differently, so that family is excluded.

**Design:** final immutable MIR identifies exact ordinary scalar leaf functions,
not methods/extern/public/closure/entry/stdlib/synthetic definitions. Budget32
locals,4blocks,16 substantive statements and acyclic CFG. Require exactly one
matching typed direct MIR call. Audit the complete emitted module for exactly
one definition and one direct call, rejecting every other symbol occurrence
(including glue/tables/addresses). No persisted facts or MIR edits. Keep original
symbol spelling/body/ABI/alignment/FP; only replace dso_local with internal.
O0, readable debug and shared builds retain original linkage. Module cap2MiB,
64helpers/1024substantive statements; deterministic MIR order. LLVM retains its
cost model and may retain, fold or inline the function. Version the artifact cache.

- [x] Read phase/backend/ABI sources; immutable baseline and full ledger211.
- [x] CHANGELOG first; freeze rev9 contract and synchronize three status views.
- [x] RED driver tests: positive scalar/generic, cost/repeated/loop/call/ABI negatives, O0/debug/shared boundaries; raw scanner adversarial references. Method/borrowed/explicit-storage fences inspected in static review.
- [x] Minimal final-module internalization plus cache revision; GREEN native/IR tests, including quoted/escaped-reference RED/GREEN.
- [x] Same-source stock O0/O2 GC/noGC functional oracles and balanced corruption controls; code-size and eight-block native/CLI cost comparisons, retaining short320 and supplementary long320 with identical binaries.
- [x] Full workspace gates, corpus, ledger/audit/status,384 source hashes, fresh independent code review and independent offline artifact audit PASS.
- [x] Structured ENG-6.1 delivery with measured costs and explicit limits; no broad speedup claim.

Review focus: token prefix/quoted/global/callback references; exact generic
instances; public/native symbols; O0 and debug stacks; integer traps and strict
FP; byte-identical unchanged controls; optimizer elimination vs real timed work.


## Measurement ruling

Initial tens-of-microseconds clocks gave large A/A control movements. Retain them;
supplement only opaque runtime rounds32→4096 using the same frozen binaries and
new wrapper/origin hashes, no rebuild. Long320results and CLI160+10warmups show
mixed directions, not consistent throughput gains. Adopt only the measured bounded
code-size rule: residual1/16/8definitions removed, .text virtual savings32/512/128
bytes in both modes. Retain debug CLI costs (f64+2.21%, unchanged control+2.20%).
Full2426/2426, corpus2310/2310, ledger211/0drift/0regression and workspace/status
checks pass. No scope/limit expansion or TypedNative cloning based on these data.
