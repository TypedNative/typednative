# The network provider: a thin direct-socket bridge in the runtime, wrapped in `std.net`

> **Status:** Design record, revision 9, 2026-12-04, **not normative**. Phase 51 rev62 (§2.24–2.32, §2.40, §2.47) is authoritative.
> Current additions: canonical async/events (§2.40) and explicit cancellable DNS (§2.47); [DNS-C1 delivery](../status/net-dns-cancellation.md) records acceptance separately.
> N0 selected direct sockets; TCP, UDP/options, split/graceful close and bounded DNS have implementations.
> Integrated network evidence is in [the N3–N5 delivery](../status/net-n3-n5-delivery.md); current TLS evidence is in [the TLS integration record](../status/net-tls-implementation.md).
> Rev44 reconciles `listen` setup with the existing API: deadlines/tokens apply to `connect` and `accept`, not listener creation.
> Adopted contracts, in order: [Transport and authority](net-transport-authority-design.md), then [TLS client/server](../plans/net-tls-specification.md).
> Phase51 rev45 adopts implemented Transport/authority; rev47 owns TLS client/server, implemented and validated on Windows/Linux, including GC/no-GC and application verification time.
> Current-status clarification: 2026-12-02; dated design and spike records retain their historical scope. The [prepared-provider gate](../status/net-prepared-provider-gate.md) records the fresh full Windows validation separately.
>
> **Revision 2** applies the research report `reports/Biblioteca C de rede para TypedNative.md` (five parallel studies; the owner
> asked to follow its recommendations). The main change: revision 1 chose **libuv**; revision 2 chooses a **direct bridge over BSD
> sockets and Winsock** and keeps libuv as the named alternative, to be measured in a time-boxed spike (N0) before the choice is
> final. N0 subsequently selected the direct engine; libuv is retained only as an alternative for a future evented API. The owner's earlier answers still hold where they are not superseded: `std.net` as a standard-library module (NET-Q2);
> a watcher thread for cancellation (NET-Q3) is **superseded, and the owner confirmed it** because the token already exposes an event the bridge can wait on
> (NET-D8); the libuv tag (NET-Q7) matters only if libuv is kept.
>
> **Reads:** [Phase 51 specification](../plans/phase-51-os-filesystem-process-library.md) (sections 2.17, 2.22, 2.23: process,
> deadlines, `CancelToken`, and §2.24–2.25 for runtime fragments and TCP), [the OS provider design](phase51-os-provider-design.md) (the blocking-call bracket, the error domain,
> the authority model), `crates/runtime-c/src/lib.rs` (the file and process layers written by hand with Windows and POSIX
> branches: the precedent for this bridge), `crates/runtime-c/src/net.c`, `crates/resolve/src/std_net.tn` (embedded by `stdlib.rs`), and the research
> report with its notes in `research_notes/Biblioteca C de rede para TypedNative/`.

## 1. Scope, non-goals, terminology, prior rules

### 1.1 The problem

Before N1, `std.net` was an empty module. N1 now supplies TCP on top of Phase 51's authority model, I/O protocols (`Reader`/`Writer`), `Deadline` and
`CancelToken`. Networking requires care around partial reads, half-close, address
families, name resolution, platform quirks and security. The owner's decision (2026-11-29): get a working, careful implementation
now through C, wrap it in TypedNative, and write a native implementation later. The research shows that for a **blocking** API the
smallest, safest "C implementation" is a thin bridge over the operating system's sockets, not an event-loop framework.

### 1.2 In scope

1. The bridge: a frozen C header of blocking primitives, and the engine behind it (direct sockets; libuv as the alternative).
2. The TypedNative wrapper: types, authority, errors, deadline and cancellation, close and split semantics.
3. Where the code lives (`std.net`, the runtime) and how it is built, linked and tested.
4. The contract that makes a later native replacement a drop-in.

### 1.3 Non-goals

- TLS, HTTP, WebSocket and name resolution beyond a first `resolve` (section 6).
- An asynchronous or evented API. v1 is blocking, with a deadline and a token.
- Socket options beyond a closed set (section 3.5), multicast, raw sockets, Unix-domain sockets, socket passing.

### 1.4 Terminology

- **Bridge**: the C code behind `std.net`. Its header is the **seam**: the only thing the TypedNative wrapper knows.
- **Engine**: what implements the header. Candidates: **direct** (BSD sockets and Winsock) and **libuv**.
- **Handle**: an opaque pointer the bridge returns; the wrapper owns it and closes it on drop.
- **Token event**: the operating-system object a signaled `CancelToken` owns (a Windows manual-reset `Event`, a POSIX pipe read end).

### 1.5 Prior rules this design retains (no change)

- `OsError` is a closed set of 13 arms and stays closed; the network has its own error enum (NET-D6).
- A blocking call is bracketed against the collector (`TN_GC_BLOCKING`, Phase 51 I1b).
- A deadline is monotonic (`Deadline`, section 2.22); a token is observed by waits (section 2.23).
- Authority is explicit: no ambient network (Phase 51 section 2).
- An aggregate does not cross the C boundary by value (E4906); a `Slice<T>` exposes no pointer.

## 2. Decisions

| ID | Decision | Status | Rationale / alternatives |
|---|---|---|---|
| NET-D1 | The engine is a **direct bridge**: `poll` (with the token's pipe) on Linux, `WSAEventSelect` with `WaitForMultipleObjects` (socket event plus the token event) on Windows, one wait per blocking call, and the system `getaddrinfo` on a helper thread for names (NET-D12). **libuv is deferred to a future evented API** after the N0 result (§5a). | Selected at N0; direct engine implemented and Windows/Linux validated | libuv is an asynchronous framework: a blocking call becomes a state machine over `uv_run` plus a timer, a state flag, a watcher and handle draining; cancelling `connect` or `write` means `uv_close`, which destroys the socket; the loop time is cached (`uv_update_time` before each timer); and one loop per socket plus `accept` runs into the Windows IOCP association trap (a socket already associated with another loop's IOCP falls back to slow emulation). It also sets a Windows 10 floor (`_WIN32_WINNT=0x0A00`) and links nine system libraries. The repository already wrote its file and process layers by hand with Windows and POSIX branches, so owning the differences is precedent, not a new burden. Risk of the direct bridge: the Windows edge cases (section 3.6), mitigated by the conformance suite. |
| NET-D2 | The **C boundary is the seam**: engine-independent opaque handles and scalar blocking primitives, with remaining milliseconds/token for waits and partial byte counts. N1's actual declarations are in `std_net.tn` and `net.c`; §3.1 sketches the larger planned surface, not a shipped header. A shared **conformance suite** gates the current and any replacement engine. | N1 and N4/N5 implemented; Windows/Linux evidence in the N3–N5 delivery | No loop or callback type reaches TypedNative; the separate `Other(i32)` diagnostic accessor retains an OS code only for unmapped failures. |
| NET-D3 | **No third-party dependency for the direct socket engine.** The bridge is first-party C in `crates/runtime-c`. TLS is a separate, delivered fragment using pinned OpenSSL3.5.9 under Phase51 §2.32/TLS.6.3. Libuv remains a possible future engine; explicit DNS uses separately pinned c-ares under Phase51 §2.47; the original hypothetical libuv vendoring rules do not describe the adopted TLS build. | Selected and implemented for direct sockets; TLS dependency delivered separately | Removes the vendoring, embedding and upkeep cost from v1. |
| NET-D4 | **`std.net` is a standard-library module** (owner, 2026-11-29). Its TypedNative part is embedded text like `std.fs`; its C part is a **net fragment of the runtime**: a separate C text compiled lazily into a cached object (the `runtime_object` mechanism) and linked, with `ws2_32` on Windows, **only into a program whose non-stdlib sources name `std.net` or a `.net` member (Phase 51 rev 39)**. TLS has separate implemented offline provider build/cache and semantic module activation (section 4.1); this does not establish a general native-library table. | Adopted and implemented; Phase51 §2.24–2.25 | Keeps `ws2_32` and the socket code out of every other program (the property the allocation counters already have) without a new build mechanism. |
| NET-D5 | **Addresses are numeric in v1.** `SocketAddr` holds a family, 16 bytes, a port and, for IPv6, a decimal `scope_id`. `flowinfo` is not part of equality or hash. The parser is strictly canonical: exactly four decimal octets with no leading zeros, no shorthand, no octal or hexadecimal forms, ports `0..=65535`. Wildcard binds are explicit constructors (`any_v4`, `any_v6`), never a default. `is_loopback` and `is_private` unwrap IPv4-mapped IPv6. Name resolution is a separate function (NET-D12). | Implemented; Phase51 §2.25 | Rust parsed `0127.0.0.1` as `127.0.0.1` while other software read it as octal, enabling allow-list bypass (CVE-2021-29922). Go moved to a comparable value type with zones (`netip`); zones were the hard part. |
| NET-D6 | `NetError` is its own closed enum: `InvalidInput`, `InvalidState`, `AddressInUse`, `AddressNotAvailable`, `ConnectionRefused`, `ConnectionReset`, `ConnectionAborted`, `NotConnected`, `TimedOut`, `Cancelled`, `HostUnreachable`, `NetworkUnreachable`, `PermissionDenied`, `MessageTooLarge`, `Unsupported`, `Other(i32)`. `WouldBlock` and `Interrupted` never surface. `TimedOut` and `Cancelled` are distinct arms. A short read or write is a value, not an error. | Implemented; Phase51 §2.25–2.26 | The WASI error set is the closest precedent to a closed-set design. `MessageTooLarge` is the truncated datagram (libuv reports `UV_UDP_PARTIAL`; POSIX `MSG_TRUNC`; Winsock `WSAEMSGSIZE`). |
| NET-D7 | **Authority.** `NetAuthority` comes from `ProcessContext.net`. Phase51 rev45 adds immutable `restrict`/checked `clone`, independent operation rights and exact numeric endpoint/port rules intersected with every ancestor. Resolve grants lookup only; connect checks the final numeric address. Binds and every UDP send are checked, with retained send rights and explicit wildcard/dual-stack behavior. | Adopted and implemented, Phase51 §2.30 | Prevents hostname/DNS aliases, alternate forms and datagram sends from bypassing attenuation. |
| NET-D8 | **Deadline and token are per call.** Connect, accept, stream/datagram and resolver waits have plain, `_until(Deadline)` and `_cancellable(token, Deadline)` forms. Listener creation (`listen`) has neither deadline nor token variants. The wrapper converts the deadline to the remaining milliseconds on **each** call (recomputed, never cached), so `write_all` and a later TLS handshake share one budget. The bridge waits on the socket **and the token event in one wait**; there is **no watcher thread**. A polled token (no event) is read by bounded wait slices of 20 ms. **Latency target: a signaled token ends the call in under 2 ms (p99)**; a polled token only within 20 ms, so a caller that needs prompt cancellation must use `CancelToken.signaled()`. | Implemented; Phase51 §2.25–2.28 | The token already exposes an event; waiting on it in the same set removes a thread, a join and a race. It also keeps the `TN_GC_BLOCKING` bracket around one system wait, not around an event loop. |
| NET-D9 | **Close and split.** A socket owns its handle and has a drop obligation. `close(move self): Result<void, NetError>` reports the close error; `shutdown_write` is idempotent and identical on every OS; a graceful close helper does shutdown write, drains to end of stream under a deadline, then closes. **`split(move self)`** returns `Result<TcpSplit, NetError>`, an owning carrier with one-time extraction of its read/write halves (dropping the write half sends a FIN), instead of `try_clone`. Simultaneous split I/O uses the implemented shared readiness dispatcher in §3.7, validated on Windows/Linux. `SO_LINGER` is not exposed; an abortive close, if ever needed, is a separately named operation. | Implemented; Phase51 §2.27 | `try_clone` shares options and shutdown effects between handles and is a known source of confusion; WASI exposes separate input and output streams; Rust and Go give no delivery guarantee on drop. |
| NET-D10 | **After a timeout or a cancellation** (one rule on every OS): a `read`, `accept` or `recv_from` that consumed no bytes leaves the socket usable; a `write` returns the bytes already accepted (`Ok(n)` with `n < len`) and the socket stays usable unless the OS reports it broken; a `connect` abandons the attempt and leaves no socket. A stream layered over a socket (TLS later) is **poisoned** by a timeout inside a record. | Implemented; Phase51 §2.25–2.26 | Go's deadlines are absolute and a timed-out write may return `n > 0`; Rust's per-socket timeout surfaced as `WouldBlock` on Unix and `TimedOut` on Windows; a Java `SSLSocket` closed both endpoints on one timeout (JDK-8261783). |
| NET-D11 | **Options are a closed set.** `nodelay` and `keepalive` (an on/off flag with separately tunable idle time, probe interval and probe count) are options with effective flag getters; `v6_only` has an **explicit** default (off for a dual-stack listener, documented) rather than the OS default. `reuse_address` is **not** a user option: a listener gets the platform-correct behavior implicitly (`SO_REUSEADDR` on POSIX; `SO_EXCLUSIVEADDRUSE` on Windows, set before `bind`). | Implemented; Phase51 §2.26 | On Windows `SO_REUSEADDR` allows port hijacking and WASI makes the implicit choice per OS; `socket2` documents that setting options during a non-blocking connect errors on Windows. |
| NET-D12 | **Names (N5, implemented).** `NetAuthority.resolve(name, port)` and its deadline/token variants call the system `getaddrinfo` (`GetAddrInfoW` on Windows) on a **process-wide resolver pool capped at 4 workers and 16 queued requests** (§3.8), returns **all** addresses, and on a deadline or cancellation abandons the result without releasing an occupied worker until the lookup actually finishes. The explicit `resolve_dns*` family adds private c-ares channels with real local cancellation; legacy behavior remains unchanged. | Implemented; Phase51 §2.28 (system), §2.47 (explicit DNS) | `getaddrinfo` gives `/etc/hosts`, nsswitch and the Windows resolver behavior for free; libuv's `uv_getaddrinfo` shares a 4-thread pool with file I/O and can only cancel work that has not started; c-ares had five security releases between April 2025 and October 2026. |
| NET-D13 | **TLS seam.** `Transport<E>` composes the existing I/O protocols with budgeted operations and immediate consuming close (Phase51 rev45). The separate TLS specification (rev47 §2.32) retains application verification time and explicit trust/SNI/ALPN. Mbed TLS4.1.2 was an earlier feasibility candidate; pinned OpenSSL3.5.9 is the production provider. | Transport and TLS implemented; Windows/Linux validated | The [TLS integration record](../status/net-tls-implementation.md) records GC/no-GC acceptance and application verification time installed before path construction. Earlier Windows probes remain feasibility evidence. |

## 3. Observable behavior and invariants

### 3.1 The bridge header (the seam)

One header, integers, `Ptr<u8>` and lengths. Names are illustrative; the contract is the conventions.

```c
typedef struct tn_net tn_net;                       // opaque socket handle
// All calls: timeout_ms < 0 = no limit; token = 0 = none. Results >= 0 are values; < 0 is -(NetError code).
tn_net* tn_net_tcp_connect(const uint8_t* addr, int32_t family, uint16_t port, uint32_t scope,
                           int64_t timeout_ms, int64_t token, int32_t* error);
tn_net* tn_net_tcp_listen (const uint8_t* addr, int32_t family, uint16_t port, uint32_t scope,
                           int32_t backlog, int32_t* error);
tn_net* tn_net_tcp_accept (tn_net* listener, int64_t timeout_ms, int64_t token, int32_t* error);
int64_t tn_net_read  (tn_net*, uint8_t* buf, uint64_t cap, int64_t timeout_ms, int64_t token);  // 0 = end of stream
int64_t tn_net_write (tn_net*, const uint8_t* buf, uint64_t len, int64_t timeout_ms, int64_t token); // bytes accepted
int32_t tn_net_shutdown_write(tn_net*);             // idempotent
int32_t tn_net_local_addr(tn_net*, uint8_t* addr, int32_t* family, uint16_t* port, uint32_t* scope);
int32_t tn_net_peer_addr (tn_net*, uint8_t* addr, int32_t* family, uint16_t* port, uint32_t* scope);
int32_t tn_net_set_option(tn_net*, int32_t option, int64_t value);
int32_t tn_net_close(tn_net*);                       // the close error, if any
// UDP: tn_net_udp_bind, tn_net_udp_send_to, tn_net_udp_recv_from (datagram truncation = MessageTooLarge), same conventions.
```

Rules every engine keeps:

1. No engine type appears; the address is 16 raw bytes plus a family tag (4 or 6) plus a scope, so no `sockaddr` (an aggregate) crosses.
2. Every blocking call uses `tn_gc_blocking_call`, exported by the main runtime because the fragment is a separate C translation unit. Its `TN_GC_BLOCKING` bracket covers the provider operation; it does not grant access to runtime-private macros or token structs.
3. A call waits on **the socket and the token event together** (NET-D8); the remaining time is the wait timeout, recomputed after
   every `EINTR` or spurious wake.
4. An error is a stable negative category code; the wrapper maps it to `NetError` (NET-D6). Engine-specific codes never leave the bridge.
5. A call never returns a partial result silently as an error: a short write is a positive count.

### 3.2 The engine mechanics (direct)

- **Linux target design:** `socket(... SOCK_CLOEXEC)` set non-blocking, `poll` on `{socket, token pipe}`; `connect` returns `EINPROGRESS`, then `poll`
  for writability and `SO_ERROR`; `accept4`; `EINTR` retried with the recomputed timeout; `MSG_NOSIGNAL` on send.
- **Windows target design:** synchronized successful `WSAStartup` once per process (never `WSACleanup` while sockets live); `WSASocketW` with
  `WSA_FLAG_NO_HANDLE_INHERIT`; `WSAEventSelect` plus `WaitForMultipleObjects` on `{socket event, token event}`; failed
  non-blocking connect read through `WSAEnumNetworkEvents`; `closesocket`. **`WSAPoll` is not used**: it did not report a failed
  non-blocking connect before Windows 10 2004 (Microsoft marked it "Won't Fix" in 2012 and curl abandoned it), and it cannot wait on a non-socket.
- **Both:** `IPV6_V6ONLY` set explicitly, `TCP_NODELAY` set explicitly, `SIO_UDP_CONNRESET` disabled on Windows UDP sockets (so an
  ICMP port-unreachable does not surface as a spurious `ConnectionReset` on `recv_from`), no `SO_LINGER`.

### 3.3 The wrapper

```text
export struct SocketAddr { family: IpFamily, bytes: [u8; 16], port: u16, scope: u32 }   // Copyable
export struct TcpStream   { handle: Ptr<u8> }   implements ops.Drop, Reader<NetError>, Writer<NetError>, Flush<NetError>
export struct TcpListener { handle: Ptr<u8> }   implements ops.Drop
export struct UdpSocket   { handle: Ptr<u8> }   implements ops.Drop
NetAuthority.connect / connect_until / connect_cancellable (self, addr, [token,] [Deadline]): Result<TcpStream, NetError>
NetAuthority.listen (self, addr, backlog): Result<TcpListener, NetError>
NetAuthority.listen_with_options (self, addr, backlog, options): Result<TcpListener, NetError>
TcpListener.accept / accept_until / accept_cancellable
TcpStream.read_until / read_cancellable, write_until / write_cancellable, shutdown_write, local_addr, peer_addr,
          split(move self): (TcpReadHalf, TcpWriteHalf), close(move self): Result<void, NetError>
```

`TcpStream` implements `core.io.Reader<NetError>` and `Writer<NetError>` over the plain forms, so `read_to_end`, `BufReader`,
`BufWriter` and `copy_to` work unchanged. `read` returns `0` only at end of stream; a timeout is `Err(NetError.TimedOut)`.

Listener creation is synchronous setup, with no deadline/token variants (Phase51 rev44).
The incoming-connection wait is `accept`; NET-D8's three-form rule applies to that wait and
the other waiting operations, not to `listen`, bind, immediate option changes or resource release.

### 3.4 Invariants

- A socket is closed exactly once, at its drop or at `close(move self)`; no wait is in flight when the handle is freed.
- The post-timeout contract of NET-D10 holds on every OS.
- A cancelled call leaves no thread, no timer and no pending overlapped request behind (the direct engine uses none).
- Nothing blocks the collector (rule 2 of section 3.1); a collection can run while another thread is inside `read`.
- `--no-gc`: the bridge uses `malloc` and the wrapper closes on drop, so it composes; the bridge never allocates from the collector.

### 3.5 Limits (v1)

TCP client and server, UDP, IPv4 and IPv6, the options of NET-D11. No multicast, no raw sockets, no Unix-domain sockets, no socket
passing, no non-blocking mode, no multiplexing of several sockets in one call (a later `Poller` is a separate design).

### 3.6 Permitted divergence, and the Windows edge cases the suite must pin

The [P2 follow-up](../status/net-p2-follow-up.md) implements synchronized Winsock initialization, checked socket setup with rollback and explicit close-error propagation. N3–N5 subsequently implemented atomic non-inheritance at socket creation/accept, with Windows/Linux validation in the [delivery record](../status/net-n3-n5-delivery.md).

Error mapping for conditions that differ by OS (`ConnectionAborted` vs `ConnectionReset`, `HostUnreachable` vs `NetworkUnreachable`)
is implementation-defined within the closed set. The 20 ms slice bounds one OS wait, not thread scheduling latency. The suite checks polled-token p99 below 40 ms (20 ms slice plus scheduling allowance); it checks the stricter existing signaled-token target at p99 below 2 ms, not p90. Record p50/p90/p99, sample count and host with each run; no hard real-time maximum is promised. The
conformance suite pins: failed non-blocking `connect` on Windows, UDP reset suppression, dual-stack listener behavior with
`v6_only` off, a cancel racing a completion, a short `write` above the socket buffer, half-close in both directions, and `accept`
after the listener closes.

### 3.7 N4 implementation: simultaneous read and write after `split`

**Implemented under Phase 51 §2.27.** `stream.split()` consumes the stream and returns `Result<TcpSplit, NetError>`.
The carrier exposes `take_reader` and `take_writer`, each succeeding once; repeated extraction is `InvalidState`.
Drop releases untaken halves. This avoids experimental partial moves and borrowed tuple destructuring.
Each half may move to another thread, but is not shareable for two same-direction operations. It shares a reference-counted connection
state with the other half. It does not duplicate the socket or start a helper thread. The existing N1 handle must not be exposed through
two wrappers: `WSAEventSelect` has one event association per socket and a second registration replaces the first.

**Readiness and synchronization:**

1. On Windows, register one persistent `FD_READ | FD_WRITE | FD_CLOSE` mask for a connected, split socket. Establish it before publishing
   either half; connection completion is settled before splitting. Neither half may replace that mask. Accepted sockets must first lose
   the listener's inherited association and receive their own connection association.
2. One short connection mutex coordinates `WSAEnumNetworkEvents`, readiness/error latches and nonblocking `recv`/`send` attempts. It is
   never held across a wait, allocation, resolver call or user callback. Separate manual-reset direction events wake the reader/writer;
   either waiting thread may dispatch the shared socket event under that mutex, preserving notifications for **both** directions.
   Wait on the socket event, the caller's direction event and its token event together; a polled token keeps the 20 ms slices.
3. A would-block result clears only its own direction latch/event under the same mutex as the attempt. Dispatch also uses this mutex,
   so an arrival between the attempt and arming a wait cannot be erased by the other half. `WSAEnumNetworkEvents` atomically collects
   records and resets the shared event; no half calls `WSAResetEvent` to clear the other half's notification. A stale direction event
   causes a new nonblocking attempt, with deadline/token rechecked, never an unbounded spin. Native `recv`/`send` report EOF and connection errors; `FD_CLOSE` wakes both directions so these results remain observable.
4. On Linux, each half polls the shared descriptor for its own direction plus its own token pipe. The descriptor stays nonblocking and
   is not closed until both halves and all operations have released the shared state. Only lifetime/shutdown state needs coordination;
   there is no Windows event record to consume. No thread owns a mutex while polling.
5. Each direction has its own deadline and cancellation. Cancelling a read must not cancel or close a write; a write returns its accepted
   prefix on cancellation. Check the token/deadline before side effects and between chunks, not only after would-block. Once a syscall
   has completed, report its bytes; a concurrently arriving cancellation cannot undo them.

**Lifetime:** each operation borrows its owning half, preventing its drop during that operation. Dropping/closing the write half performs
one idempotent `shutdown_write` and releases its reference; it does not wait for peer EOF or claim delivery. The read half can still drain
the peer. Releasing the read half does not terminate the writer. Only the last reference closes the socket and frees connection/direction
events; teardown cannot race another operation. Explicit half-close reports its shutdown error and, if it is the last owner, the final
close error; drop ignores errors. `close_gracefully` consumes an unsplit stream, shuts down writes and drains to EOF under one deadline (and optional token), then closes even after error; the primary failure wins a cleanup error.

**N4 acceptance gates (Windows and Linux):** simultaneously fill both directions beyond the socket buffers while draining them; cancel
only one direction and prove the other still transfers; race FD_READ/FD_WRITE with event dispatch and wait arming; read through FIN while
writing; drop each half in both orders; verify exactly one socket release and no leaked events. Use deterministic dispatch barriers and
allocation/close counters as well as loopback stress, so a lost-wake failure is reproducible. Native tests inject dispatch/arming races; see the delivery for current results.

References: Microsoft [WSAEventSelect](https://learn.microsoft.com/en-us/windows/win32/api/winsock2/nf-winsock2-wsaeventselect)
documents replacement and accept inheritance; [WSAEnumNetworkEvents](https://learn.microsoft.com/en-us/windows/win32/api/winsock2/nf-winsock2-wsaenumnetworkevents)
documents atomic enumeration/reset. The native suite verifies these constraints with replacement-mask and lost-wake negative controls.

### 3.8 N5 implementation: bounded system name resolution

**Implemented under Phase 51 §2.28.** Keep the system resolver for hosts files and OS naming policy, but use a separate,
process-wide pool with **at most 4 worker threads and 16 queued requests** (20 admitted requests total). These are initial internal
budgets, not public configuration or a new dependency. Do not use the compiler/CPU pool or add replacement threads when a lookup stalls.
If measurements later justify other budgets, revise them explicitly; do not silently grow the pool.
Initialize the pool with synchronized one-time publication; callers cannot observe partially initialized workers or queue events.
Thread/event allocation failure must roll back resources before reporting the N5-specified error, without exceeding the worker cap on retry.

| Situation | Proposed behavior and ownership |
|---|---|
| Admission has capacity | Copy/validate the request into one owned native job and enqueue it. A worker claims it under the queue lock, then releases the lock before calling the system resolver. |
| All 16 queue slots are occupied | The calling thread waits for admission with the **same absolute deadline and token**. Do not create a job, helper thread or secondary overflow queue. Capacity waits use the collector bracket. |
| Token set/deadline expired before admission or dispatch | Return `Cancelled`/`TimedOut`; do not call the resolver. Workers recheck abandoned/expired jobs before dispatch. |
| Cancellation/timeout while queued | Remove the job under the queue lock, release its queue slot and owned input, wake admission waiters and return promptly. |
| Cancellation/timeout during an active lookup | Detach the caller's interest and return promptly. The worker and active slot stay occupied until the OS call really returns; cancellation does not create spare capacity or a replacement worker. |
| Late completion after abandonment | Worker frees all system results and the job. It touches no caller stack, TypedNative slice or freed completion event. Release the active slot only now. |
| Completion while caller is waiting | Publish owned numeric addresses/error under the job lock and wake that caller. The caller copies the settled result through the provider boundary; all system allocations are freed exactly once. |

The queue lock owns the queued-to-active transition. A job has synchronized queued/active/done ownership and an abandonment flag, so completion and abandonment
have one cleanup owner even when they race. A level-triggered capacity event/pipe and per-job completion notice are waited on with the token event; only polled tokens use 20 ms slices. Each caller owns its token reference until its wait ends; active workers do not borrow it.
The deadline includes admission and queue time and is not restarted at dispatch. Token/deadline checks precede consuming a completed result;
already delivered results cannot be recalled. No detached worker writes into GC-managed memory while the collector considers the caller blocked.

Pool saturation is backpressure, not a surfaced `WouldBlock` or a new `NetError` arm. A plain no-deadline call can wait indefinitely when
all OS lookups are stuck; bounded callers still return under their deadline. Resolver error mapping, input validation and allocation-failure
handling are specified in Phase 51 §2.28. Returning **all** addresses means no silent result truncation to fit a capacity budget.
This is not an in-process DNS cache, nor a hard cancellation of `getaddrinfo`.

At process shutdown, stop admission and discard queued jobs. An active OS lookup must not be joined without a bound or have its backing
state freed beneath it: the worker owns that native state until completion, or the OS reclaims it at process exit. A future unloadable
provider would need an additional shutdown contract; it is outside this proposal.

**N5 acceptance gates:** inject a fake resolver that blocks all 4 workers; enqueue 16 more jobs; the 21st caller times out without creating
a fifth worker or an overflow job. Cancel queued jobs and prove their slots recover without resolver calls. Cancel all active callers and
prove their slots remain occupied, then release the fake resolver and check late-result cleanup and reuse. Race abandonment/completion
with allocation counters and verify deadline accounting includes admission/queue time. Finally test real `localhost` resolution on Windows
and Linux, including all returned address families. Do not rely on external DNS speed or an unreachable public hostname for timeout tests.

## 4. Interactions with existing features

### 4.1 Build and link: the net fragment of the runtime

- `crates/runtime-c` gains `NET_RUNTIME`, a C text with the Windows and POSIX branches, compiled to its **own object** through the
  existing `runtime_object` mechanism (key: text, `-O`, PIC, target flags, `clang --version`; same cache directory; entry names carry
  their size; `TN_RUNTIME_CACHE=0` disables it). The separate C object uses the runtime exports `tn_gc_blocking_call`, `tn_cancel_wait_handle`, `tn_cancel_is_set` and `tn_clock_monotonic_ns`. It cannot use runtime-private macros or token structs. The token accessor returns its event or pipe descriptor, or zero for a polled token.
- The driver links the object, and `ws2_32` on Windows (nothing extra on Linux), **only when non-stdlib program sources name the network module or a `.net` member**, as Phase 51 rev 39 specifies. Loading `std.context` alone loads `std.net` but must not link the fragment. Weak runtime stand-ins return `Unsupported` without the fragment. Detection now uses adjacent lexer tokens (`.` and the identifier `net`): spaces/newlines/comments cannot hide the reference, and literal/comment text cannot activate it. Template interpolation is code and is inspected. The same detector gates frozen-C E9003; see [P1 follow-up](../status/net-p1-follow-up.md).
- TLS has implemented offline provider build/cache and semantic activation through imports, aliases and reexports; TCP-only programs do not build/link TLS. See the [TLS integration record](../status/net-tls-implementation.md). This provider-specific implementation does not establish a general native-library table. The earlier research notes retain their cache and vendoring comparisons.
- The frozen C backend is not extended: a program detected as naming `std.net` is refused there with E9003 (ENG-5.3).

### 4.2 The C boundary (Phase 49)

The bridge keeps every shape the boundary refuses: no struct by value, no varargs, no function pointer handed to TypedNative. The
only `extern(native)` functions `std.net` declares are the `tn_net_*` above, as `std.fs` declares `tn_os_*`.

### 4.3 Where it lives

- `crates/resolve/src/stdlib.rs`: the real `STD_NET` (the types of section 3.3 and the extern declarations); the module table entry exists.
- `crates/runtime-c`: `NET_RUNTIME` (section 4.1), its tests, and the POSIX compile check in `posix_backend.rs`.
- `crates/link`: the extra object and the system library when program sources name the network, not on module load alone.
- `std.context`: the `net` field of `ProcessContext` (implemented in N1, Phase 51 rev 39).

### 4.4 Authority, deadline, token, GC, threads

- **Authority:** NET-D7.
- **Deadline and token:** NET-D8; the wrapper hands the bridge the remaining milliseconds and the token handle.
- **Collector:** rule 2 of section 3.1.
- **Threads:** a socket may move to another thread and be used there, but not by two threads at once (`ThreadTransferable`, not
  `ThreadShareable`; `@thread_safe` is not asserted). A `split` halves may be used from two threads (one reads, one writes); the
  implemented bridge makes that safe with separate direction leases and shared readiness/lifetime state (§3.7), validated on Windows/Linux in the [N3–N5 delivery](../status/net-n3-n5-delivery.md). N1 alone did not support simultaneous users.

### 4.5 Historical alternative-engine licensing; TLS delivered separately

libuv is MIT with a `LICENSE-extra` (BSD-2 for `tree.h`, ISC for the `inet` files and a Joyent notice) that must travel with it;
Mbed TLS is Apache-2.0; c-ares is MIT. A third-party notices file lists each. libuv receives security fixes only on the latest 1.x
series (CVE-2020-8252, CVE-2021-22918, CVE-2024-24806 were real), so a vendored pin needs an update routine, not a freeze.

The preceding licensing paragraph records alternative-engine research. The delivered TLS dependency is pinned OpenSSL3.5.9, governed by [TLS.6.3](../plans/net-tls-specification.md#TLS.6.3) and the [vendored manifest](../../third_party/tls/manifest.json); the direct socket engine remains first-party C.

## 5. Implementation increments (historical checkpoints)

| Step | Content | Evidence |
|---|---|---|
| N0 (**done 2026-11-29, section 5a**) | **Time-boxed spike** (the decision point of NET-D1). A minimal TCP echo (`connect`, `listen`, `accept`, `read`, `write`, `close` with deadline and token) written twice: the direct engine and, for comparison, libuv at the latest stable tag found by checking the upstream tags (verified 2026-11-29: the latest is **v1.53.0**, commit `840404ce8ba7`, 2026-09-24; v1.52.1 is the previous tag; record the commit actually built). Same loopback conformance cases for both, on Windows and WSL. Record lines of C, cold and warm build time, embedded size, and which Windows cases each engine fails. | A table of the measurements and a written decision: the direct engine stays if it passes the suite and stays under about 2000 lines; otherwise libuv enters with the changes listed in the research report (no loop per socket, `uv_update_time`, persistent async and timer, a closed socket after a `connect` or `write` timeout, no `uv_getaddrinfo`). |
| N1 (**implemented 2026-11-29, section 5b**) | The TCP bridge seam, net fragment, wrapper `TcpStream`/`TcpListener`, numeric `SocketAddr`, `NetError`, authority and I/O protocols. C harness and TypedNative integration suite. | At the N1 checkpoint, echo on Windows/WSL, refused/in-use, half-close and parser rejection cases were covered; reset, accept/close racing and full setup failure coverage were still acceptance work. Subsequent setup/close, reset and invalid-accept evidence is recorded in the [P2](../status/net-p2-follow-up.md) and [N3–N5](../status/net-n3-n5-delivery.md) deliveries; the N1 label alone is not the later conformance claim. |
| N2 (TCP forms present in N1; validation hardened in revision 5) | Timeouts and cancellation: `_until`, `_cancellable`, the single wait on socket plus token event, the polled-token slice, the post-timeout contract. | A read with a 200 ms deadline is `TimedOut` and the socket is reusable; a token set from another thread ends an `accept` (`Cancelled`); a connect to a closed port is `ConnectionRefused` within the deadline; a second read after an event wake respects its deadline; preset cancellation consumes neither queued connection nor bytes; a collection while another thread blocks in `read` remains an outstanding acceptance case. |
| N3 (implemented) | UDP (`bind`, `send_to`, `recv_from`), the options of NET-D11, `MessageTooLarge`, Windows reset suppression. | Loopback datagram round trip; a truncated datagram is `MessageTooLarge`; `v6_only` observable. |
| N4 (implemented; §3.7) | `split` with simultaneous read/write, half lifetime and graceful close; numeric-address attenuation is subsequently specified/implemented by Phase51 rev45 §2.30. `ProcessContext.net`, Reader/Writer and plain close already landed in N1. | Bidirectional pressure, independent cancellation, no event theft or lost wake, close races and exact resource release; adapters `read_to_end`, `BufReader`, `copy_to`. |
| N5 (implemented; §3.8) | Bounded resolver pool, capacity wait under the same deadline/token, queued removal and active-result abandonment. Numeric-address allow-list checks belong to connect, not DNS. | Fake resolver holds all 4 workers and 16 queue slots; overflow/queued/active cancellation, capacity recovery and late-result cleanup; loopback/localhost integration on Windows and Linux. |

Every step is tested only on loopback (no external network in tests), on Windows and on Linux through `scripts/linux-probe.ps1`.

## 5a. N0 result (2026-11-29): the direct engine stays

The spike (`reports/net-spike/`, git-ignored: `net_bridge.h`, `net_direct.c`, `net_uv.c`, `test.c`, libuv v1.53.0 at commit `840404ce8ba7`) implemented the
same blocking header twice (IPv4 TCP: connect, listen, accept, read, write, shutdown, close, deadline and token) and ran one loopback suite on both.

| Measure | Direct engine | libuv v1.53.0 engine |
|---|---|---|
| Lines of C (the engine) | 198, one file, Windows and POSIX branches | 139 in the spike, **plus 37 library files** (12 common and 25 Windows) |
| Cold build, Windows, `-O2`, serial | 1.5 s (with the suite) | 10.3 s for the library, plus the engine |
| Linked size of the test executable | 156 KB | 409 KB |
| Windows system libraries | `ws2_32` | `ws2_32 iphlpapi userenv psapi dbghelp ole32 shell32 advapi32 user32 synchronization` |
| Suite on Windows | all cases pass | echo, read-after-timeout and the multi-thread cases do not run (below); write after a timed-out write fails |
| Suite on Linux (WSL2) | all cases pass | not run (time-box) |
| Cancel latency, signaled token, Windows | p50 0.009 ms, p99 0.27 ms, max 0.36 ms | p50 0.07 ms but **p99 16 ms** (the 15.6 ms timer tick); with `timeBeginPeriod(1)` p50 1.0 ms, p99 2.5 ms |
| Cancel latency, Linux | p50 0.034 ms, p99 0.10 ms | not run |
| Write timeout | partial count (320 KB on Windows, 2.6 MB on Linux), socket usable | the in-flight chunk cannot be recalled: the socket is poisoned |

What the spike found, beyond the numbers:

1. **Windows `send` accepts a whole large buffer** on a non-blocking socket (256 MB in 111 ms with no reader). A short write on timeout therefore needs
   `send` capped per call (the engine uses 64 KiB); the conformance suite now pins it.
2. **libuv cannot be used from several threads with one loop**, and a loop per thread breaks `accept` on a listener created by another thread (the loop
   association trap). The libuv engine therefore needs a dedicated loop thread with request posting, which the 139 lines do not include.
3. **libuv cannot wait on a foreign event**: the token is polled by a timer, so cancel latency is bounded by the timer resolution; the alternative is
   the watcher thread of revision 1.
4. **libuv has no recall for a write** in flight, so NET-D10 (a timed-out write returns its count and the socket stays usable) cannot hold; the engine
   must close the socket, contradicting the contract.

**Decision (NET-D1): the direct engine is the v1 engine.** It passes the whole suite on both systems under the stated limit (198 lines, far below the
2000 of NET-Q1), meets the 2 ms cancel target by a factor of seven, and has no dependency to vendor. libuv is dropped from v1 and stays only as a
possible engine for an evented API later (section 6). Not covered by the spike, and the next steps in N1: IPv6 and UDP, `connect` to an unroutable
address with a deadline, `getaddrinfo`, `SIO_UDP_CONNRESET`, dual-stack `v6_only`, and the Linux run of the libuv engine (not needed for the decision).

## 5b. N1 result (2026-11-29): TCP over loopback is implemented

Built as specified in Phase 51 rev 38 and rev 39: `crates/runtime-c/src/net.c` (the fragment: one wait on the socket and the token, `send` capped at
64 KiB, IPv4 and IPv6, `_GNU_SOURCE` for `accept4`), `crates/resolve/src/std_net.tn` (the wrapper), `link::Fragment` (an object of its own, cached like the runtime),
and the suites `crates/runtime-c/tests/net.rs` (the bridge, with `net_suite.c`) and `crates/driver/tests/net.rs` (a TypedNative program). Both pass on Windows and on
Linux (WSL2). Signaled-token cancel latency through the bridge: p50 0.01 ms, p90 0.1 ms, p99 0.3 ms on Windows.

Two corrections to this design that the implementation forced:

1. **The linking rule is "a source of the program names `.net`", not "the module is loaded" nor "the IR references the symbols".** `ProcessContext.net` makes
   every program that imports `std.context` load `std.net`, and the bodies of its functions are emitted into the IR even when unused, so both tests would link the
   fragment (and `ws2_32`) into every such program. The runtime instead carries **weak stand-ins** for the `tn_net_*` symbols that answer `Unsupported`, so a program
   that does not use the network links and runs unchanged, and the real fragment replaces them when a source names `.net` (same approach as the allocation
   counters, `program_names_a_counter`). Pruning unused standard-library bodies would remove the need; it is not planned.
2. **The `net` field of `ProcessContext` landed in N1, not N4**, because a program has no other way to obtain the authority. The allow-list on the numeric address
   (NET-D7) is now separately specified and implemented in Phase51 rev45 §2.30.

Found while writing the wrapper (language, not network): `let write x = y` where `y` is a variable makes `x` an alias of `y` (S15), so a loop index declared that way
changes its source; the std code uses a plain `let` for a mutable owner. Not registered as a gap: it is the specified rule.

N3–N5 add UDP/options, split/graceful close, bounded DNS and atomic non-inheritance at creation/accept (Windows `WSASocketW`/`AcceptEx`; Linux `SOCK_CLOEXEC`/`accept4`). The original N3–N5 checkpoint deferred Transport/attenuation; Phase51 rev45 subsequently delivers both. The frozen-C E9003 guard and trivia-independent fragment detection are present in `driver/src/pipeline.rs`. Initialization, setup rollback and explicit close errors are covered by the [P2 follow-up](../status/net-p2-follow-up.md). Earlier timeout/cancellation and p99 evidence is recorded in `docs/status/net-validation-follow-up.md` and the [P1 follow-up](../status/net-p1-follow-up.md).

## 6. Deferrals

| Deferral | Impact | Criterion to start |
|---|---|---|
| HTTP | Outside the TLS profile. | Remains a separate package concern over `Transport`. |
| Broader DNS policies | [Happy Eyeballs candidate racing](../plans/phase-51-os-filesystem-process-library.md#P51.2.28.happy) consumes the system resolver result. Explicit cancellable `resolve_dns*` is delivered with pinned c-ares (§2.47); system `resolve*` still abandons active calls. | [Explicit DNS options](../plans/phase-51-os-filesystem-process-library.md#P51.2.47.options) cover search domains, numeric servers and TCP. [Internationalized names](../plans/phase-51-os-filesystem-process-library.md#P51.2.47.idna) use the host ICU provider. [Authenticated DoT](../plans/phase-51-os-filesystem-process-library.md#P51.2.47.dot) uses the TLS client and c-ares message codec. [DNS over HTTPS](../plans/phase-51-os-filesystem-process-library.md#P51.2.47.doh) uses a bounded HTTP/1.1 POST exchange over the same authenticated TLS transport. |
| Broader event integration | Async/events is delivered by Phase51 §2.40 over canonical cold Tasks and native readiness. | Additional event APIs require a concrete consumer and a separate contract. |
| The general native-library table | TLS already has provider-specific offline build/cache and lazy activation. | A general table remains separate from the delivered TLS integration. |
| Native sockets (no OS-level wrapper beyond syscalls) | The direct engine is C. | When the header and the conformance suite have stabilized (the point of NET-D2): a native engine passes the same suite. |
| Additional raw socket features | [Raw IP sockets](../plans/phase-51-os-filesystem-process-library.md#P51.2.26.u8) cover protocol-specific IPv4 and IPv6 traffic. [Passing connected sockets](../plans/phase-51-os-filesystem-process-library.md#P51.2.25.pass) uses Linux SCM_RIGHTS. [Unix-domain streams](../plans/phase-51-os-filesystem-process-library.md#P51.2.25.unix) and [UDP multicast](../plans/phase-51-os-filesystem-process-library.md#P51.2.26.u5) have their own contracts. | On a concrete consumer. |

## 7. Open questions and the spec changes this design would need

| ID | Question | Impact | Recommendation |
|---|---|---|---|
| NET-Q1 | The N0 thresholds: how many lines, how much build time and which Windows failures make libuv preferable? | The engine choice. | About 2000 lines of C for the direct engine, any Windows case it cannot pass after one focused attempt, or a build over a few seconds cold at `-O0`. Anything else keeps the direct engine. |
| NET-Q2 | Package or `std.net`? | -- | **Decided (owner, 2026-11-29): `std.net`** (NET-D4). |
| NET-Q3 | Does a token cancel promptly (< 2 ms at p99)? | The cancellation guarantee. | **Measured (Windows, 2026-11-29):** a manual-reset `Event` set from another thread wakes `WaitForMultipleObjects` in p50 0.009 ms, p99 0.2 ms over 2000 runs, with rare scheduler outliers of 10-13 ms (not a hard real-time bound). N0 also measured Linux pipe + `poll` (p99 0.10 ms, §5a). Revision 5 checks the real bridge at p99 below 2 ms for signaled tokens and below 40 ms for polled tokens (20 ms wait slice plus scheduling allowance), on both hosts. **Confirmed by the owner (2026-11-29): the single wait replaces the watcher thread.** |
| NET-Q4 | Export the collector bracket to the bridge? | -- | **Resolved**: the separately compiled fragment calls the exported `tn_gc_blocking_call`; only the main runtime uses the macro. |
| NET-Q5 | One `NetAuthority` capability or split? | Least-privilege granularity. | One in v1, every entry point a method on it (NET-D7). |
| NET-Q6 | May a socket move to another thread? | Server patterns. | Allowed (`ThreadTransferable`); two `split` halves may be on two threads. |
| NET-Q7 | Which libuv tag? | Only if libuv is built. | **Verified 2026-11-29: v1.53.0** (commit `840404ce8ba7`, 2026-09-24) is the latest and supersedes v1.52.1; N0 records the commit it builds. |
| NET-Q8 | Windows minimum version. | The direct engine works on older versions; libuv requires Windows 10. | State the project minimum; do not raise it for `std.net`. |
| NET-Q9 | `reuse_address` and `v6_only` defaults. | Behavior of listeners. | Implicit platform-correct reuse (NET-D11); `v6_only` explicit and documented. |
| NET-Q10 | Does `CancelToken` expose its event to the bridge as `tn_cancel_event`? | A small runtime accessor and a test. | Implemented in N1 as `tn_cancel_wait_handle`; a polled token returns zero. |
| NET-Q11 | Is the conformance suite a Rust test harness over C (like `os_process.rs`), TypedNative programs, or both? | Reusability by the native engine. | Both: a C harness for the bridge and TypedNative programs through the wrapper; the native engine reuses the TypedNative programs. |

Already promoted: Phase 51 rev 38/39 specifies runtime fragments (§2.24), TCP, authority, deadlines and tokens (§2.25); rev 40–43 specifies UDP/options (§2.26), split/graceful close (§2.27) and resolver capacity, ownership and error mapping (§2.28). CHANGELOG entries preceded implementation. This design revision changes no frozen normative rule. Phase51 rev47 §2.32 and TLS.6.3 own the delivered TLS native dependency requirements; current implementation evidence is in the [TLS integration record](../status/net-tls-implementation.md).

## 8. Readiness (AUTHORING checklist)

- [x] Scope, non-goals, terminology, prior rules (section 1).
- [x] Decisions with IDs, status and alternatives (section 2).
- [x] Observable behavior, invariants and limits (section 3).
- [x] Interactions and retained rules (section 4).
- [x] Open questions and deferrals with criteria (sections 6 and 7).
- [x] The owner's answers to NET-Q2 (2026-11-29) and the instruction to follow the research recommendations.
- [x] NET-Q3: the owner confirmed the single wait in place of the watcher thread (2026-11-29).
- [x] N0 records the engine decision (§5a); Phase 51 rev 38/39 and their CHANGELOG entries precede N1.
- [x] Bounded resolver admission, abandonment and acceptance cases implemented (§3.8).
- [x] Concurrent split readiness, lifetime and acceptance cases implemented (§3.7).
- [x] Promote N3–N5 contracts before implementation (Phase 51 rev 40–43).
- [x] Token-based fragment detection preserves whitespace/comment equivalence and ignores literal/comment text.
- [x] Synchronized Winsock initialization, checked setup rollback and explicit close errors have fault-injection regressions.
- [x] Atomic non-inheritance and GC-during-network-wait coverage on Windows/Linux; exact evidence in the delivery.
