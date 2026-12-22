# Async suspension implementation plan

> Execute task by task with TDD. Native compiler implementation plus one independent runtime worker; fresh whole-change review before delivery. No further approval gate: the owner approved the design and requested implementation, validation and commit.

**Goal:** Cold Task<T>, real suspension/resumption and correct ownership/GC, with static suspension/I/O effects and structured joins.
**Architecture:** Normal core.task.Task<T> owned handle, canonical async-output metadata, retained HIR/MIR await/task nodes, compiler-owned stable MIR frames and a single-thread cooperative runtime.
**Tech stack:** Rust workspace, LLVM backend, native C11 runtime, clang/WSL/cargo-zigbuild.
**Spec:** docs/design/async-suspension-design.md revision2 and Phase47 rev83; allocator effects Phase50 rev118.

## Global constraints

Preserve unrelated WIP. Implement against isolated HEAD7678a1fa under target/async-await/implementation-source. LLVM-only; keep frozen C building with explicit async refusal. No OS-thread executor, no detached tasks or I/O reactor. Do not relax existing ownership/no-GC checks. Update ledger records after every run. Execute all available gates, retain explicit unavailable/pre-existing failure evidence under ENG-5.1/ENG-4.5, and commit only this scoped change; no push.

## Review focus

- Managed values live only in a suspended frame: force collection and resume exact content.
- Task drop before first poll and at each pending state: exact initialized/moved Drop counts and allocation balance.
- Borrowed receiver/arguments through task moves and wrappers: reject owner death and retain external returned-view loans.
- Nested synchronous driving and joins: never reenter a running task; children join before parent locals drop.
- Generic immediate-only versus suspending/I/O instances: separate per-instance effects and reject only unsafe CPU-work calls.

## Task 1 — Normative adoption and red controls

Files: phase47 spec, CHANGELOG, README, IMPLEMENTATION_PLAN; tests/parallel/async_cold_call.tn and .expected; docs/ledger/probes/ASYNC-COLD-CALL.tn and probes.tsv.
- [x] Adopt approved contract at rev81 before product code, keep Partial, verify status consistency.
- [x] Pin cold-call output0/42/1 (baseline1/42/1), argument evaluation once, unstarted body/Drop and await-on-ready identity.
- [x] Register deterministic gap probe and record a red baseline. Keep baseline counts from committed7678a1fa, including independently added BOUND gap.

## Task 2 — Native cooperative task runtime

Create crates/runtime-c/src/async_runtime.h and async_runtime.c; integrate GC roots/no-GC stubs in lib.rs; add tests/async_runtime.rs and native C fixture using Scratch/include_str.
Internal ABI (uintptr_t handles):
- tn_async_new(spec): handle; tn_async_data(handle), tn_async_output(handle): address.
- tn_async_step(handle): int64 ready1/pending0; tn_async_run(handle): void (drive same executor).
- tn_async_take(handle): address, mark output consumed; tn_async_release(handle): void.
- tn_async_yield_task(): handle; tn_async_scope_enter(): scope; tn_async_scope_leave(scope): void; tn_async_spawn(handle): void (transfer ownership).
FrameSpec has eight pointer-sized fields in order: data_size,data_align,output_size,output_align,data_desc,output_desc,resume,destroy. Resume callback int64(data,output), destroy callback void(data,output,int64 mode), with mode0 unfinished,mode1 completed output retained,mode2 output consumed. Use existing typedesc layout for tracing; null descriptor permits conservative roots in native fixtures. Zero memory before publication, register roots through destroy, remove before free; no safepoint after root removal and before returning to caller that moves out output. Do not hold root lock during callbacks. Checked layout/alignment and owned system allocations in both GC modes.
- [x] Native tests fail before symbols exist, then cover cold/pending/ready/taken lifecycle, yield/interleaving, scoped/nested joins, non-reentrancy, root survival during Drop, no-GC balance and invalid-state traps.
- [x] Runtime queue is TLS per executor/thread, shared across lexical scopes; scopes have child counts, callbacks restore their saved lexical scope. No helper threads or blocking I/O polling.

## Task 3 — Type and HIR task semantics

Files: resolve core.task module/registry; ty tables/cx/check/collect/expr/substitution/properties; hir data/lowering/walkers.
- [x] Add normal @trusted_access @thread_bound Task<T> with one opaque owned handle and Drop calling tn_async_release; yield_now constructs Task<void>. Seed/load module automatically for async code.
- [x] TypeTables.async_outputs maps DefId to logical T; callable FnSig ret is Task<T>. Logical return checks/HIR body retain T. Generic/method/interface substitutions preserve it.
- [x] Canonical task-output and deferred await-result projection normalize on substitution; awaiting ready values is identity. Preserve async and Await in HIR. Await consumes Task handles.
- [x] Prove type/AST/HIR tests, duplicate-use and thread-bound rejection; no runtime/API-shaped name heuristics.

## Task 4 — MIR frames, execution and cleanup

Files: mir data/lowering/walkers/verify/ident; analyses access/alias/drop/storage; codegen-llvm frame emission and runtime declarations; driver backend guard; minimal frozen-C exhaustive handling.
- [x] MIR retains AsyncAwait and async function metadata, scope enter/exit and enqueued async spawn. Ordinary await drives; async await returns pending with stored PC.
- [x] Build stable target-aligned frame slots from canonical locals/access/drop flags. Constructor captures arguments once, with borrowed references versus owned copies distinguished. Resume has state dispatch and returns readiness; destroy follows existing Drop facts at the relevant state.
- [x] Move completed T out once before frame release, preserve output rooting during destroy and transfer returned loans. Never return a pointer into the destroyed frame.
- [x] Outline ordinary async spawn blocks/calls as child tasks; preserve CPU spawn. Join on every scope exit before local cleanup.
- [x] Prove cold call, nested await, multi-await loops/branches, generic/method calls, interleaving, dropped tasks, borrowed owners, forced GC and no-GC balance at O0/O2.

## Task 5 — Effects, full acceptance and commit

Files: canonical instantiated effect summaries, interface ceilings, parallel verifier, stdlib effect declarations; tests for safe/unsafe generic and dynamic helper paths; docs/status and ledger.
- [x] Infer construction versus latent task effects separately; mark awaited task driving MaySuspend. Infer actual generic instances; explicit conservative interface ceiling for dynamic calls. OS I/O remains MaySuspend/OpaqueIO.
- [x] Reject transitively suspending/I/O operations in CPU parallel, including helpers/closures/interfaces. Prove safe immediate-only specialization remains accepted; do not whitelist by textual function name.
- [x] Run focused Windows/Linux O0/O2 GC/no-GC tests, entire corpus, build/check/clippy/fmt/doctests and complete prepared-TLS nextest. Run ENG5.2 baseline ECS suite/IR comparison and timings.
- [x] Reverify ledger/audit/status, add red/green probe closures, record exact source/compiler hashes and ENG6 report.
- [ ] Independent whole-change review: tool failed before review; no independent clearance. Main review and regression evidence remain recorded.
- Delivery action: stage only accepted async files/hunks, verify the staged source against immutable acceptance, create the explicitly requested commit and report its actual hash; preserve foreign WIP, no push.

## Rulings and progress

- Ruling: Native orchestration with one disjoint runtime worker — the runtime ABI can be tested independently while the primary compiler changes remain local; no repeated implementation handoffs.
- Ruling: Advance the implementation baseline to7678a1fa after the independent AsPath commit, preserving prior4f6e1677 investigation evidence. Do not absorb current close/watcher WIP.
- Current: runtime/Task/HIR/MIR/LLVM suspension, structured joins, output-access propagation and concrete effects are implemented in the isolated source. Approved supplemental contracts are adopted at Phase47 rev83 and Phase50 rev118.
- Refreshed Windows/Linux async41/41 each, analyses384/384, diagnostics27/27, compatibility32/32 and corpus2453/0 pass. Build/check/clippy/doctests/fmt pass.
- Complete prepared-provider nextest2865/2865 passes,one existing ignored benchmark,1031.093s,without filtering; debugger11/11 and public TLS21/21 pass. The previous enumeration blocker is closed; known baseline region-string risk and the original oracle/evidence remain retained.
- Final compiler ab6b53a0 ledger OPEN6/DRIFT0/REGRESSION0/ok245; audit passes. ECS reachable LLVM20/20 identical; fresh15-pair replay ratios0.951-1.051, exact outputs. Status remains Partial; subsequent compiler20087b10 ledger/audit also pass with the same counts and the complete Windows gate passes.
- Fresh-context reviewer tool failed before review; no independent clearance. Main reviewed frame/root/drop/effect transitions and added bounded-summary, generic-return, disjoint-field and ordinary-library regressions.
- Evidence: docs/status/async-suspension.md and structured ENG6.1 delivery. Source integration and the requested Git commit follow verification of the exact staged payload; the actual resulting hash is reported with delivery. No push.
