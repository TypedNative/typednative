# std.net async operations and readiness events

> Revision1,2026-12-03. **Owner-approved2026-12-03. Adopted by Phase47 rev84 and Phase51 rev55; implementation in progress.**
> Runtime investigation and ledger baseline:a23fb021. During the read-only design work, the independent filesystem delivery committed d2f98529 (Phase51 revision54). Implementation must refresh its frozen baseline from the then-current committed HEAD before changing product code; the earlier ledger is not relabeled as a run on d2f98529. The owner requested the async/events API, Windows/Linux O0/O2 GC/no-GC validation, ledger replay and commit. The previously approved async/await design explicitly excluded the I/O wake/wait contract; this document proposes that next contract.

## 1. Intent, sources and approach

Expose actual asynchronous network operations as cold core.task.Task results. A pending socket must release the executor to other runnable tasks. Preserve existing blocking network APIs, explicit/attenuated authority, closed error domains, buffer ownership and application-supplied TLS verification time.

Authoritative sources: Phase51 sections2.3–2.5,2.24–2.30 and2.32 plus the adopted TLS specification; Phase47 revision83 section15; DESIGN-3.9/3.10/3.11; canonical async-suspension-design.md and async-output-access-and-allocator-effects.md. The current async scheduler only requeues yield-pending tasks. The existing native TCP sockets already use nonblocking mode, but their bridge waits internally for one operation. Reusing those blocking bridge calls from an async body would still block the executor.

| Approach | Consequence | Recommendation |
| --- | --- | --- |
| Shared readiness reactor, additive async methods on existing resources | Reuses native socket ownership and errors; requires real park/wake and registration teardown | Recommended |
| Separate parallel hierarchy of async sockets/readers/writers | Duplicates capabilities/adapters; unnecessary because current sockets are already nonblocking | Not proposed |
| Worker per operation or repeated yield around socket retries | Occupies workers or polls continuously; does not provide the requested event-driven task execution | Rejected |

The owner approved this approach and scope2026-12-03. No new dependency, public Future/poll implementation protocol or general executor API is proposed.

## 2. Public scope

The increment covers native TCP, UDP, split TCP directions, bounded system resolution, and generic TLS client/server. Public types and names below are proposed additions; they are not existing symbols.

| Resource | Proposed cold operations |
| --- | --- |
| NetAuthority | connect_async, resolve_async |
| TcpListener | accept_async, readiness_async(readable interest) |
| TcpStream | read_async, write_async, readiness_async, shutdown_write_async |
| TcpReadHalf / TcpWriteHalf | read_async / write_async and their valid readiness directions |
| UdpSocket | recv_from_async, send_to_async, readiness_async |
| TLS | handshake_client_async, handshake_server_async and an AsyncTlsStream over AsyncTransport |

Each waiting operation follows the existing naming family: base, `_async_until(..., Deadline)` and `_async_cancellable(..., read CancelToken, Deadline)`. Its logical result is the corresponding existing Result; calling it returns Task<Result<...>>. Cancellation-token and buffer borrows are held by the cold task under the existing access rules. Address/options validation and socket creation occur when driven, not merely when constructing the task. Listener creation, binding, immutable metadata queries and simple options remain immediate setup operations; adding async spelling to them would not add an actual wait.

Read/write operate on the same initialized borrowed Slice<u8> contracts. TCP short I/O/EOF, vectored-adapter behavior where reused, UDP datagram boundaries/zero-length datagrams/truncation reporting and native error mapping retain their existing meanings. New public async owned-buffer/codec protocol families are not part of this increment. Existing owned settlement contracts remain binding wherever an owned result/buffer is used.

`Interest` has readable, writable and combined interest; `Readiness` reports readable/writable hints, without raw OS flags. A close/error wakes the applicable interest, and the actual I/O reports EOF or its error. Readiness neither reserves data nor promises the next I/O completes; a subsequent async operation may park again. Invalid directions on a listener or split half return InvalidInput. No WouldBlock arm is added to NetError, and interrupted calls are retried internally.

The public API uses core.task.Task rather than callbacks. The event engine is internal; no ambient Reactor.current() grants authority. Generic I/O/TLS algorithms must have one implementation body, following DESIGN-3.10. Thin ready/blocking entry adapters may synchronously drive that common logic. Duplicating a generic algorithm into fn and async-fn versions, or weakening static effects, is not allowed.

## 3. Executor wake/wait contract

Preserve the existing Task representation and move/Drop/GC semantics. Extend the internal task state with a distinction between runnable-pending (yield) and externally blocked-pending (event/deadline/token). Keep the current two-result callback ABI if internal registration state can convey that distinction; no public ABI or user future protocol is added.

- A running task has a current-task identity separate from its lexical scope identity.
- A pending child records the awaiting parent. An event wakes its leaf and makes the dependent chain runnable without polling a running task again.
- Registration is armed before returning pending, with an immediate readiness recheck or equivalent platform guarantee. Wake-before-park must not be lost.
- Blocked tasks are not repeatedly appended to the runnable queue. Harvest event notifications and expired deadlines nonblockingly on scheduler turns even when runnable work remains, so a yield-heavy sibling cannot starve I/O. If the queue is empty, the driver blocks on the registered event set and nearest absolute deadline. Cooperative yield still behaves as before.
- Ready tasks and wake records use generations/lifetime tokens so a late notification cannot resurrect a released task or a reused socket descriptor.
- Nested synchronous driving and lexical joins share this executor. No detached work, task migration or application code/Drop on helper threads.
- Reactor waits use the existing GC-blocking boundary; suspended frames and completed untaken outputs remain roots through cleanup.

Network fragment linking remains lazy. Installing native event hooks/creating OS wait resources happens at first driven use, with rollback on failure; imports do not start a reactor, open sockets or create workers.

## 4. Native readiness implementation

Recommended initial implementation: Linux poll over sockets/cancellation/completion descriptors and the nearest deadline; Windows the existing WSAEventSelect socket events with OS thread-pool wait notifications feeding one executor wake queue. This is an implementation recommendation, not a promise of IOCP or epoll. Backend-specific helper choices may change if conformance is preserved; do not add artificial public64-handle or FD_SETSIZE limits.

Windows wait callbacks only publish a native registration identity and wake the executor. They must not poll tasks, access managed buffers, execute user code or run destructors. Removal disarms notification, releases dispatcher locks, drains/cancels outstanding callbacks, then frees registration state. The documented Windows sequence is SetThreadpoolWait(NULL), WaitForThreadpoolWaitCallbacks(TRUE), CloseThreadpoolWait; closing alone does not establish callback quiescence. See [Microsoft CloseThreadpoolWait](https://learn.microsoft.com/en-us/windows/win32/api/threadpoolapiset/nf-threadpoolapiset-closethreadpoolwait) and [SetThreadpoolWait](https://learn.microsoft.com/en-us/windows/win32/api/threadpoolapiset/nf-threadpoolapiset-setthreadpoolwait).

Linux completion notifications may use a pollable eventfd or pipe, with ownership and close rules; [eventfd(2)](https://man7.org/linux/man-pages/man2/eventfd.2.html) documents its integration with descriptor readiness. Windows keeps the socket event subscription/fanout synchronized with existing split read/write waits instead of replacing another direction's registration unsafely.

Native waits never retain caller-managed byte pointers. Perform nonblocking recv/send/accept/connect progress on the executor thread, then await a native event leaf if needed. Each retry obtains buffer addresses afresh from live canonical frame inputs. A registration retains the relevant native resource/token state until disarmed. This avoids asynchronous kernel writes into memory whose Task was dropped.

Capture native error payloads per operation before suspending. Reading a thread-local last-error value after another task ran is not a valid conversion of NetError.Other. Internal event outputs use an explicitly checked layout with status/native-code fields; tests assert concrete size/alignment/offsets, not C-backend agreement.

## 5. Deadlines, cancellation, partial progress and destruction

Use the original absolute monotonic Deadline across admission, retries and waits; never restart a timeout after a wake. Already-cancelled tokens and expired deadlines are checked at the same boundaries as the corresponding frozen operations. Preserve existing zero-length and validation precedence rather than inventing a global reordered rule. Where both stop conditions are checked together, the existing token-before-deadline precedence remains.

Successful partial writes settle with their accepted byte count under the existing TCP rules. A cancellation/timeout cannot roll back bytes already transferred. No-data read/accept cancellation leaves TCP usable; failed/cancelled connect closes its provisional socket. Registration errors are mapped through existing errors; task allocation retains the existing runtime allocation-failure policy.

Dropping an unstarted task performs no network I/O. Dropping a parked task first removes/drains its wait registrations, then releases captured handles and frames. Drop must not wait for peer data or peer shutdown. Drop is not equivalent to cancelling the caller's shared token. Active application I/O is never offloaded to an unbounded worker pool. Callback cleanup cannot retain the dispatcher lock while waiting for a callback that needs that lock.

A native operation must bound per-poll progress and return control when other tasks are ready. Choose private syscall/byte budgets using the existing64-KiB send cap and native TLS step bounds; public correctness must not depend on an exact quantum. Spurious readiness is handled by rearming, not spinning. CPU-heavy application code and provider CPU steps are still cooperative, not preemptively cancellable.

## 6. DNS and TLS integration

DNS reuses the existing process-wide pool:4 workers and16 queued jobs, no overflow allocation/replacement workers. Queue-space admission and job completion become event sources. Pending admissions keep no extra native jobs; completion notification owns native state. Cancelling a queued lookup removes it; cancelling/dropping an active lookup abandons delivery while retaining its worker until the OS call finishes. This increment does not claim real cancellation of the underlying system DNS query.

Propose a narrow AsyncTransport<E> contract whose operation factories return Task<Result<...>> with explicit immediate/latent ceilings. AsyncTlsStream<T: AsyncTransport<E>, E> is needed because the existing TlsStream<T: Transport<E>, E> has a blocking transport bound. Preserve the old type/API and share one TLS protocol/driver algorithm between ready/blocking and async entry adapters. No duplicate generic TLS handshake/read/write logic, no AsyncReader/AsyncWriter hierarchy, no compiler recognition by textual API names and no new language associated-type/equality rule is assumed. Choose private adapters/state helpers with existing language features and prove their borrowing in both GC modes before broad integration; a compiler defect is reported/fixed under the adopted semantics rather than silently bypassed.

TLS uses the existing pinned provider/state engine, verification/name/ALPN rules and error domains. Application verification timestamps are installed exactly where the frozen TLS contract requires, before chain/path selection; do not replace them with a wall-clock lookup. Await transport progress on WANT_READ/WANT_WRITE. Preserve poisoning on failed TLS operations, explicit shutdown semantics and existing CPU-step/cancellation checkpoints. No TLS split, mTLS, system roots, revocation or session-resumption expansion.

## 7. Acceptance

- Deterministic native event tests: lost-wake boundaries, park/unpark, more than64 registrations on Windows, multi-interest fanout, EOF/reset/error, handle reuse, remove-before-ready, callback drain and stale notifications.
- Loopback TypedNative TCP/UDP, split duplex, server/client interleaving, backpressure, partial writes, zero-byte datagrams, deadlines and shared-token cancellation. Hold one peer silent while unrelated tasks complete; assert blocked tasks are not continually polled.
- Explicit resource/loan guards through moves, wrappers and task factories; reject owner death, mutation during pending borrowed I/O and forbidden CPU parallel effects. Force GC while parked and during Drop; exact no-GC allocation/handle balance on every cancellation/destruction path.
- Bounded fake DNS: queue admission, queued/active abandonment, wake races, late result cleanup and no worker growth. Real tests use localhost, not external DNS.
- TLS client/server and custom asynchronous transports; same common driver with ready adapters; interleaved distinct application timestamps, timeout/cancellation/poisoning, native allocation balance and original provider limits.
- Windows and Linux: O0/O2 x GC/no-GC for public/runtime acceptance. LLVM-only new support; frozen C still builds and refuses unsupported task lowering explicitly.
- Full prepared-provider Windows gate, relevant Linux runtime/driver/corpus coverage, build/check/clippy/doctests/fmt/status checks, applicable ECS comparison and final ledger/audit. No full-Linux-workspace claim without that actual run.
- Evidence records immutable source/compiler hashes, all intermediate failures and exact counts; every ledger run is recorded in AGENTS. Commit only the scoped change, preserve concurrent close/watcher/Phase51 work, no push.

## 8. Adoption and boundaries

After owner approval, adopt this in the next unused Phase47/Phase51 revisions/sections, CHANGELOG first, synchronized banners/index/roadmap. Preserve the independently committed Phase51 revision54 and its ongoing status evidence; do not invent a frozen revision number in advance. Then write the dependency-ordered implementation plan and red controls before product edits.

Author choices open to correction: additive *_async spelling, the readiness hint shape, covering TCP/UDP/split/DNS/TLS in this increment, the narrow AsyncTransport/AsyncTlsStream surface and the initial native wait mechanisms. The owner approved these choices2026-12-03. Existing async/await semantics are already approved and are not being reopened.

Outside this contract: async filesystem/process APIs, public user-defined futures/executors, event callback APIs, real DNS syscall cancellation, Unix/multicast/raw/socket passing, extended TLS features, HTTP/HTTPS and changing global OS/security configuration.


## Builder check

A fresh read-only builder check reported “nothing important left” for planning this proposal. This is not owner approval or an implementation/code review. A subsequent clarification makes event harvesting during runnable work explicit; the later independent filesystem commit changes the baseline to refresh, not this proposed network contract.
