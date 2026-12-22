# std.net async/events implementation plan

> Execution: main implements executor/reactor and integration; disjoint native/network, DNS and TLS workers may work against the fixed ABI below. Continuous execution is already owner-approved; no additional plan permission gate. Fresh whole-change review and immutable acceptance before the requested commit.

**Goal:** Event-driven std.net Task operations on Windows/Linux, O0/O2, GC/no-GC.
**Architecture:** Reuse current nonblocking socket resources; park native event leaves and propagate wakes through canonical Task parents. One generic TLS driver serves blocking/ready and async adapters.
**Tech stack:** Rust workspace, LLVM, native C11, Win32 wait notifications, Linux poll, existing bounded DNS pool and pinned TLS provider.
**Spec:** Owner-approved docs/design/net-async-events-design.md rev1; Phase47 rev84 §15.3, Phase51 rev55 §2.40. Existing frozen contracts still apply.

## Constraints and ABI

- Baseline is immutable committed d2f98529, preserving independent filesystem revision54. Only docs/status/phase-51.md is foreign WIP; do not stage/overwrite it. Baseline and final ledger runs must be recorded in AGENTS immediately.
- TEMP/TMP/TMPDIR and all build/cache/scratch paths are below TypedNative. LLVM-only new lowering, frozen C still builds. No global security/temp configuration changes. No push.
- Main owns crates/runtime-c/src/{async_runtime.h,async_runtime.c,async_io.h,async_io.c,lib.rs}, crates/resolve/src/stdlib.rs, crates/resolve/src/std_net_async_core.tn, LLVM runtime fragment selection, specs/integration/gates.
- Network worker owns net.c, net_udp.c, net_split.c, net_async.c, std_net_async.tn and its own native/public tests.
- DNS worker owns net_dns.c, std_net_dns_async.tn and DNS async tests.
- TLS worker owns std_net_tls.tn, std_net_tls_async.tn and TLS async tests. One shared generic driver; no duplicated fn/async-fn protocol algorithm.

Internal C header `async_io.h` (main provides):

```c
typedef struct { int64_t value, code; } tn_async_io_result; /*size16 align8 offsets0/8*/
typedef int64_t (*tn_async_io_probe)(void*, tn_async_io_result*, uintptr_t*, int64_t*);
typedef void (*tn_async_io_destroy)(void*, int64_t mode);
typedef struct {
    int64_t deadline_ns, token;
    tn_async_io_probe probe;
    tn_async_io_destroy destroy;
} tn_async_io_spec;
uintptr_t tn_async_io_new(const tn_async_io_spec*, void* owned_state);
```

Probe runs ONLY on executor thread: return1 with final value/code, or0 with a valid OS waitable and interest bits1(read)/2(write). It may change waitable on later probes (DNS capacity->completion). Probe never blocks and never retains managed byte pointers. Native state is owned on constructor entry. Destroy receives the existing frame mode0(unfinished),1(ready untaken),2(taken); unconsumed native output handles must be disposed on modes0/1 and transferred only on2. Deadline is absolute monotonic ns (-1 or max-i64 is infinite); token is existing native token handle, borrowed through the outer Task's source loan. Generic leaf output is Task<AsyncNetResult>, two i64 fields matching the C result; errors capture native code per operation.

Network bridge ABI (worker provides): `tn_net_async_ready_task(h,mask,deadline_ns,token)->usize`; nonblocking try_read/try_write/try_accept plus connect-task with exact declarations in std_net_async.tn; public operations preserve legacy rules. Main provides `AsyncNetResult {value:i64,code:i64}`, Interest{Readable,Writable,ReadWrite}, Readiness{readable:bool,writable:bool}, `async_error(result,code):NetError`, `native_async_result(handle:usize):core.task.Task<AsyncNetResult>` in std_net_async_core.tn. No foreign signature returns Task directly.

DNS ABI: `tn_net_async_resolve_task(name_ptr,name_len,port,deadline_ns,token)->usize`; returns native DNS result handle or negative network code in AsyncNetResult. State copies validated name into native task-owned storage without admitting an overflow job; pool remains4 workers/16 queued jobs. Complete untaken results are freed by native destroy.

AsyncTransport<E> (network worker declares): read_async_cancellable(write self,write Slice<u8>,read CancelToken,Deadline):Task<Result<usize,E>>; write_async_cancellable(write self,read Slice<u8>,read CancelToken,Deadline):Task<Result<usize,E>>; shutdown_write_async_cancellable(write self,read CancelToken,Deadline):Task<Result<void,E>>. All slots have immediate NONE and latent MaySuspend/OpaqueIO ceilings. TCP stream implements it. TLS consumes this exact contract.

NET_RUNTIME remains the legacy standalone synchronous native test fragment. Main adds NET_ASYNC_RUNTIME using the same C fragments with TN_NET_ASYNC_RUNTIME defined and appends net_async.c; LLVM network emission uses it. New async DNS pieces in net_dns.c are macro-guarded, so old native standalone tests do not acquire unresolved async symbols. No new std.net fragment dependency for programs using only yield.

## Review focus

1. Native wake arrives before park, while parent is running, or after disposal; no lost wake/reentry/use-after-free.
2. Yield-heavy siblings must not starve socket/deadline harvesting; idle executor must block, not spin.
3. Socket/DNS native handles completed but output not taken; Drop closes exactly once; raw error payloads survive interleaving.
4. Shared socket read/write interest and more than64 Windows waits; split and existing sync waits remain valid.
5. TLS async generic adapters preserve borrowed buffer lifetimes and application verification time; no duplicated generic driver.

## Tasks

### 1. Baseline, adoption and red controls
- [x] Record approved rev84/rev55 adoption in CHANGELOG before product edits; synchronize Partial views and status checker.
- [x] Freeze/build d2f98529; run ledger/audit and record actual counts/hash.
- [x] Add native event test and observe missing ABI failure; network/DNS/TLS workers add missing-API/type controls before implementation.

### 2. Core event leaf and parent wake
Files: async_io.h/.c, async_runtime.h/.c, runtime-c tests async_events.rs/.c.
- [x] Implement current-task/parent-child waiting, blocked versus runnable pending, generation-safe wake, nonblocking harvest each turn and blocking idle wait.
- [x] Native leaf owns state, output and registrations. Disarm/drain callbacks before free; preserve roots across user Drop.
- [x] Prove ready/pending/taken/drop, >64 waits, token/deadline wake, lost-wake/late notification, nested await and no-GC balance at O0/O2.

### 3. Socket progress, readiness and public Task API
Files: net_async.c, net.c/net_udp.c/net_split.c, std_net_async.tn, core source/fragment wiring.
- [x] Reuse existing native ownership; try operations do not enter blocking wait. Aggregate/fan out socket interests safely.
- [x] Implement all approved TCP/UDP/split async/readiness families with existing error/authority/partial progress rules and bounded per-turn work.
- [x] Native and public loopback red/green controls, untouched sync suite and ownership/effect rejection controls.

### 4. Bounded DNS event integration
Files: net_dns.c, std_net_dns_async.tn, native/public DNS async tests.
- [x] Queue-capacity/completion notices drive leaves; no extra workers/overflow jobs; task-owned name, native-only late results.
- [x] Queue/active cancellation/drop, untaken results, deadline across admission and >16 admissions under fake resolver; real localhost controls.

### 5. Generic TLS integration
Files: std_net_tls.tn/std_net_tls_async.tn, TLS async driver tests.
- [x] One common protocol/driver algorithm for ready/blocking and AsyncTransport adapters, with exact Task-slot effects.
- [x] Client/server/read/write/shutdown families and AsyncTlsStream; preserve timestamps, errors, poisoning and existing bounds.
- [x] Same/custom transport interleaving and GC/no-GC ownership controls before broad TLS gate.

### 6. Immutable acceptance and delivery
- [x] Focused Windows/Linux O0/O2 x GC/no-GC runtime/public/error/Drop matrices and relevant corpus.
- [x] Workspace build/check/clippy/fmt/doctests/status and complete prepared-provider gate, unchanged TLS application deadlines.
- [x] Applicable ECS comparison, final ledger/audit, source/compiler manifests, ENG6 structured evidence, fresh review and material fixes.
- [x] Verify exact scoped staged source, preserve foreign status evidence, create requested commit and report actual hash; no push.

## Rulings and execution log

- Owner approval covers design and continuous implementation/validation/commit; skill plan review does not add another approval round.
- Reuse the current checkout; preserve foreign status, Unix-permission and other concurrent edits. Immutable snapshots isolate acceptance from any further independent commits.
- Native OS wait notifications may use OS pool threads, but application tasks, probes, managed access and Drop stay on the executor thread.

### Acceptance follow-up (2026-12-03)

Baseline build/ledger/audit are recorded in AGENTS. Dedicated native/public socket, DNS and TLS Windows/Linux matrices pass; the final complete-source gate remains open. Review found and corrected shutdown abandonment and caller program-storage exclusions; closure-return argument provenance and ordinary cold factory immediate/latent storage are under correction. Initial complete-gate attempts were interrupted for these concrete findings and integration failures. No final full-green or commit claim.

Immutable acceptance uses the explicit own-path whitelist over d2f98529; concurrently appearing numeric-bound checker files are excluded and preserved, together with foreign Phase51 status evidence. Prepared-provider tools and all Windows temporary/cache/build files remain under TypedNative; existing TLS application verification time and deadlines stay unchanged.

### Final acceptance (2026-12-04)

All implementation, review corrections and validation steps above are complete. Final coherent parent9cb2d7d0 includes committed filesystem rev56–61; foreign Unix-permission and status edits remain excluded and preserved. Windows complete nextest passes, Linux24 relevant binaries and public20-case matrix pass, corpus2469/0 on both, ledger OPEN5/DRIFT0/REGRESSION0/ok249 and audit pass. ECS20 reachable LLVM outputs are identical; paired timing ratios 0.955–1.053. See docs/status/net-async-events.md for the scoped ENG6 report and retained intermediate failures. The owner-authorized scoped commit follows exact index verification; no push.
