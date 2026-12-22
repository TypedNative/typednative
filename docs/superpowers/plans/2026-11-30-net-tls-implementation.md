# TLS client/server implementation plan

> Execute inline with parallel workers for the independent native provider and dependency builder. The owner requested implementation of the adopted TLS contract, retaining application time. Do not commit or push this follow-up without completing validation.

**Goal:** expose blocking authenticated TLS1.3 client/server streams over generic `Transport<E>` with immutable explicit verification time.

**Spec:** `docs/plans/net-tls-specification.md` revision 1; Phase51 §2.32. No public contract changes are planned.

**Architecture:** a pinned OpenSSL 3.5.9 LTS provider is built lazily. A synchronous native pump owns ciphertext buffers and provider state; TypedNative moves bytes through the supplied Transport, preserving E and the original deadline/token. Verification parameters belong to the individual verification context and fix application time before path construction. No native pointer to a movable TypedNative object escapes a call.

## Constraints and review focus

- TLS1.3 certificate authentication, explicit roots, SAN-only DNS/SNI and bounded ALPN; no OS roots, mTLS, resumption or downloads during build/run.
- VerificationTime range 0..=32535215999; never substitute system time, including path selection.
- Bound local inputs and decoded peer handshake work exactly as TLS.2/4; classify verification findings without clearing flags.
- Partial I/O and transport errors must not publish plaintext before authentication or permit retry on poisoned streams.
- Close and failure paths release native and language ownership exactly once under GC and no-GC, and wipe secret state.
- Import aliases/reexports must activate the native dependency semantically; TCP-only builds must avoid it.

## Tasks

- [x] 1. Pin provider/transitive sources, checksums, notices, production configuration and offline update procedure. Add lazy cache/build and semantic activation tests (red then green).
- [x] 2. Native constructors and synchronous pump: strict PEM/DER/key/profile/name validation, immutable clones, per-context explicit verification time, limits, SNI/ALPN and closed error mapping. Add deterministic native red/green tests.
- [x] 3. Embed `std.net.tls`, checked configuration wrappers and generic owned stream. Add public API tests first; implement handshake/plain/until/cancellable, I/O protocols, poisoning, shutdown, close and Drop.
- [x] 4. Exercise local in-memory and loopback client/server, one-byte I/O, actual distinct/nested clocks, EOF/close_notify, malformed input, cancellation with buffered work, failure cleanup and GC/no-GC on Windows/Linux.
- [x] 5. Review security boundaries, measure memory/CPU stop bounds, replay ledger and applicable ENG-5 gates. Update status views and ENG-6.1 evidence only for behavior actually verified.

## Implementation rulings

- 2026-11-30: Mbed TLS 4.1.2 was a feasibility candidate, not an adopted provider. Inspection found an unconditional 64KiB certificate-list rejection (`ssl_tls13_generic.c:490`) and 16-bit reassembled handshake length (`ssl_msg.c`). These cannot implement TLS.2/4's larger valid inputs by configuration. Select OpenSSL 3.5.9 LTS instead; TLS.6.3 expressly permits a conforming alternate provider. Preserve the public contract and explicit application time; do not weaken limits or substitute the system clock.
- 2026-11-30: direct consuming access to a non-Copy transport field requires experimental partial moves. Store the transport in one owning array slot and extract it with `pop` for consuming close, leaving native-state Drop armed. Forward opaque owning errors through try-else ownership extraction; implicit match payload bindings remain borrowed.
- 2026-11-30: anonymous stdlib extensions are not active at external call sites (E5004). Declare the generic stream's inherent methods in its struct, following `ArrayIterMut<T>`.

## Validation

Use repository Scratch-based Rust harnesses, deterministic local certificates and fixed times. Record failing-before controls. Run fmt/check/clippy, full nextest plus doctests, frozen C crate build, language corpus, status checker and ledger replay. Preserve concurrent filesystem implementation and prior uncommitted network work; no clean full gate claim across source mutations.
