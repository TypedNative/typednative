# TLS over Transport: client and server

> Design record, revision 3, 2026-11-30. **Not normative; production integration is implemented and Windows/Linux validated.**
> Phase51 rev47 §2.32 adopted the first TLS specification. The [current TLS specification](../plans/net-tls-specification.md) supersedes the proposals below, including the original scope for mTLS and session resumption.
> Scope of the first profile: client and server, application-supplied certificates and explicit
> trust store; no mTLS and no automatic operating-system trust-root import.

## Current implementation

The [delivery record](../status/net-tls-implementation.md) records the validated implementation and acceptance. OpenSSL 3.5.9 replaces the earlier Mbed TLS feasibility candidate: its supported per-context X509 verification time is installed before path construction, preserving application timestamps. Mbed TLS certificate-message limits could not satisfy the frozen input bounds without a fork. The proposals below are historical where superseded by the frozen specification.

## 1. Purpose and boundaries

Add encrypted authenticated streams above the blocking `Transport<E>` proposal in
[Transport and authority](net-transport-authority-design.md). TLS does not open sockets,
resolve names or grant authority. The application obtains a permitted connected transport,
then hands ownership to TLS. HTTPS remains an application/package layer above this API.

Retain Phase51 §2.22/2.23 deadlines/tokens, §2.24 fragment linking, §2.25–2.28 networking,
Phase50 §6.3 I/O protocols, and Phase24 generic interfaces. Refine only NET-D13's TLS proposal;
the existing TCP recovery contract does not become a TLS recovery guarantee.

Exclude async, DTLS/QUIC, mTLS, automatic root discovery, AIA/network certificate fetching,
OCSP fetching, session persistence/resumption, early data/0-RTT, TLS split, user verification
callbacks and an option disabling certificate verification. There is no claim of revocation
checking in this first profile. Certificate renewal and trust-root updates belong to the caller.

## 2. Approaches

| Approach | Trade-off | Proposed choice |
|---|---|---|
| One pinned portable TLS provider behind a runtime fragment, layered over generic Transport | Shared Windows/Linux behavior and in-memory conformance testing; needs explicit dependency build/lifecycle work. | Recommend a Mbed TLS feasibility spike, then pin a supported release/configuration. |
| OS-native TLS on each platform | Native stores/integration, but multiple behavioral contracts and no equivalent Linux provider built into the OS. | Defer; root imports are outside the selected scope. |
| Implement TLS/cryptography in TypedNative now | New protocol and cryptographic implementation/security maintenance, unrelated to validating this library seam. | Reject. |

Mbed TLS was an early feasibility candidate and was not selected or vendored. The
validated implementation uses OpenSSL3.5.9; the following API research is historical. The versioned
[provider API](https://mbed-tls.readthedocs.io/projects/api/en/v3.6.3/api/file/ssl_8h/)
documents BIO callbacks, name verification and ALPN; its retry/buffer-lifetime requirements
must be demonstrated by the spike. This source is mechanism evidence, not a current-version
or security-support recommendation. Release/support/security status must be rechecked at adoption.

## 3. Proposed decisions and observable behavior

| ID | Proposal | Reason / alternative |
|---|---|---|
| TLS-D1 | First profile is TLS 1.3 only, certificate-based server authentication, with ephemeral key exchange; TLS1.2, PSK-only and 0-RTT deferred. | A bounded initial profile; no automatic downgrade. |
| TLS-D2 | `TrustStore` is an owning immutable set of caller-supplied CA certificates. `ServerIdentity` owns an ordered leaf/intermediate chain and matching private key. Checked PEM/DER construction reports malformed input or key mismatch before handshake. | No ambient filesystem/root store; key bytes never appear in diagnostics. |
| TLS-D3 | Client configuration requires nonempty trust roots, explicit server identity expectation and an explicit verification timestamp; server configuration requires `ServerIdentity`. | Authentication cannot silently disappear; no ambient wall-clock API is invented. |
| TLS-D4 | `TlsStream<T,E>` owns `T: Transport<E>` and implements `Transport<TlsError<E>>`, Reader/Writer/Flush over that error. Configurations are owned snapshots; no callback or borrowed config outlives a call. | Preserves underlying errors and generic I/O without adding TLS arms to NetError. |
| TLS-D5 | `handshake_client_cancellable(move transport, read config, read token, deadline)` and server equivalent return an authenticated `TlsStream` or a typed error, consuming/closing the transport on failure. `_until` and plain helpers share the same engine. | No partially authenticated stream escapes; no handshake retry requiring caller-held native state. |
| TLS-D6 | One absolute deadline/token covers all handshake reads/writes, retries and close notifications. Successful operations expose plaintext progress only. | Ciphertext progress is not application progress; a short native write is not short plaintext success by itself. |
| TLS-D7 | Any underlying I/O/flush/shutdown failure, protocol failure, or TLS-detected I/O timeout/cancellation poisons the TLS stream. After poisoning, all further I/O/flush/shutdown returns InvalidState; consuming close/drop still works. | Opaque generic E requires no invented error classifier; preserve Transport(E) and never retry possibly advanced records. |
| TLS-D8 | Orderly EOF requires peer `close_notify`; raw transport EOF before it is UnexpectedEof. `shutdown_write_cancellable` sends close_notify before shutting down underlying output; consuming close/drop only releases resources. | Avoid accepting truncated application data; explicit graceful close has a bounded wait. |

These original author proposals are governed by the adopted TLS specification. They remain
historical where superseded; the frozen specification owns current behavior.

### 3.1 Names, certificates and SNI

Proposed first client expectation is a validated ASCII DNS name (A-labels for IDNs), without
scheme, port, path, NUL, wildcard or trailing dot. Maximum 253 bytes; each nonempty label is
1–63 ASCII letters/digits/hyphens, with no leading/trailing hyphen. Lowercase normalization
is deterministic. Raw IP identities and IP-SAN matching are deferred with explicit InvalidInput,
not coerced into DNS names. An application can still connect numerically and authenticate the
DNS identity supplied separately. The expected DNS name is both the SNI value and the certificate
reference identity; no independent override that could authenticate a different name.

Certificate identity follows [RFC9525](https://www.rfc-editor.org/rfc/rfc9525.html): use
subjectAltName DNS identities, without Common Name fallback. The only wildcard form accepted
in a certificate is an entire leftmost label, matching exactly one label. Chain/signature,
CA constraints, certificate purpose and validity checks must also pass. DNS permission or an
allowed IP does not establish certificate trust. A provider's default hostname checker must
be audited against this profile; a broader match cannot be silently accepted.

Server v1 has one identity, not an SNI callback/router. Missing SNI uses that identity. A supplied
SNI must be syntactically valid and covered by its certificate under the same DNS matching
profile; otherwise fail with UnrecognizedName. No SNI-driven file or network lookup.

### 3.2 ALPN

The adopted first profile excludes NUL IDs explicitly; all other nonzero octets remain opaque.
The earlier unrestricted-byte proposal below is superseded by TLS.3.3, not silently truncated.

Both configurations own an ordered list of opaque nonempty byte strings, each 1–255 bytes,
with no duplicate entries and total encoded vector length at most 65535. Empty list means
ALPN disabled. A server with ALPN configured selects the first entry in its preference order
also offered by the client. With a nonempty configured list on either side, missing extension
or no shared selection fails with NoApplicationProtocol. With both lists empty, handshake
succeeds without a negotiated protocol. The client rejects a server selection it did not offer.
Expose the selected protocol as an owned optional byte string; no HTTP behavior is inferred.

### 3.3 Time, entropy and secrets

Proposed client configuration explicitly supplies signed Unix seconds used as a fixed
verification instant for that handshake, including validity checks on the chain. The caller is
responsible for supplying current trustworthy time; the API must name/document this requirement.
No monotonic Deadline-to-wall-clock conversion. Production convenience for trusted wall time
requires its own reviewed OS/time contract; it is not supplied by this increment.

The provider needs cryptographic entropy from the host CSPRNG, with initialization/failure
reported and no deterministic production fallback. Test entropy injection stays test-only.
Key material is held in native owned storage, wiped using a non-elidable mechanism before
release; parsing temporaries and each failure path receive the same cleanup. Caller-owned
source buffers remain the caller's responsibility. No keys/tickets/plaintext are logged.

### 3.4 Bounded peer work (proposed profile)

Bound the initial handshake to 1 MiB of cumulative decoded handshake-message bytes,
at most 16 peer certificates, and at most 256 KiB per encoded certificate. Local identity
and trust-store parsers also need explicit input/count limits before their API is frozen.
Reject excess peer handshake/chain input as ProtocolError and close the failed handshake;
do not allocate unbounded chained messages merely because each record fits a record buffer.
The provider spike must measure peak temporary/native allocation under these limits.

TLS checks deadline/token between handshake messages, before each certificate parse and
verification step, and before publishing success. Crypto operations already executing may
finish before the next check; this blocking implementation does not promise hard real-time
preemption of one cryptographic operation. Bound key sizes and verification work in the
provider profile (TLS-Q1), and test a cancellation with buffered handshake data that does
not need another network wait. The 2 ms TCP-wait measurement is not a TLS verification SLA.
TLS-detected stop returns TimedOut/Cancelled, closes a failed handshake or poisons an open
stream, and exposes no unauthenticated application data.

### 3.5 Error and lifetime boundary

Proposed closed `TlsError<E>` arms: InvalidInput, InvalidState, TimedOut, Cancelled,
CertificateInvalid, UntrustedIssuer, NameMismatch, CertificateExpired, CertificateNotYetValid,
UnrecognizedName, NoApplicationProtocol, ProtocolError, UnexpectedEof, EntropyUnavailable,
Transport(E), Provider(i32). Freeze precedence for simultaneous certificate failures in the
future specification (see TLS-Q4); never expose provider-specific success/failure behavior.
No provider retry code, WouldBlock or Interrupted surfaces as a public TLS failure.

`E` is opaque: every underlying failure, including an underlying timeout/cancellation,
is preserved as `Transport(E)` and poisons the stream. Top-level TimedOut/Cancelled are
only checks performed by TLS itself; no cast, enum inspection or implicit classification
of arbitrary E. Tests must cover both error paths and the same terminal state.

TLS shutdown disables application writes irreversibly when it starts. Record close-notify
completion separately before invoking the underlying write shutdown. Any error poisons the
stream, including failure of underlying shutdown after notification has completed; do not
send application data or retry the notification. Repeated shutdown succeeds only after a
fully successful prior shutdown, otherwise InvalidState. This is stricter than TCP recovery.
Check poison/terminal state before empty-buffer, no-work flush or repeated-shutdown shortcuts;
in particular, a later read failure that poisons a write-shut-down stream makes another
shutdown InvalidState. Consuming close/drop remain valid in every state.

The generic wrapper owns the transport throughout handshake and I/O. Native state never keeps
an unpinned pointer to a movable TypedNative value or a caller stack/GC buffer across calls.
Use bounded owned record buffers or synchronous callback contexts whose lifetime ends before
return; the spike must select and prove one mechanism. No protocol bytes remain in flight
when native state or transport is freed. Under no-GC, every context/config/buffer releases
exactly once, including failed construction, verification failure and close failure.

## 4. Original native dependency and linking proposal

Historical proposal: the adopted TLS.6.3 requirements and [implemented provider integration](../status/net-tls-implementation.md) supersede readiness claims below.

TLS needs a distinct lazy runtime fragment plus a general native-library dependency rule;
mere `std.net` use must not link TLS. Proposed module is `std.net.tls`; verify existing
fragment discovery and module activation before freezing the spelling. Include provider
source/configuration/version/target/flags in cache identity. Pin a supported release and
checksum; preserve licenses/notices and an update procedure, with no local provider forks.
No network downloads at program build/run. Entropy and potentially blocking native work
respect the collector bracket. LLVM is the development backend; C remains frozen.

## 5. Decisions and implementation readiness

| ID | State | Resolution / remaining implementation work |
|---|---|---|
| TLS-Q1 | CLOSED in implementation | Unmodified pinned OpenSSL3.5.9 is selected; its production crypto configuration, peer bounds, lazy native activation/cache and Windows/Linux evidence are recorded in the delivery. Mbed TLS4.1.2 failed the frozen larger certificate-message bounds and was not adopted. |
| TLS-Q2 | CLOSED for public contract | TLS specification §2 defines constructor spelling, formats, ownership, clone errors and local/peer limits, as disclosed author choices. |
| TLS-Q3 | CLOSED for public contract; implementation verified | Owner explicitly retained supplied time. Production OpenSSL installs per-context verification parameters before path construction; actual concurrent/nested distinct clocks and chain choices pass on Windows/Linux, with no OS-clock fallback. The earlier scoped-time spike remains historical evidence. TLS.2.2/6.1 fixes the range/isolation requirement; OS CSPRNG is required. |
| TLS-Q4 | CLOSED for public contract | TLS.4/5 fixes failure precedence, opaque Transport(E), poison, terminal-before-empty checks and irreversible shutdown. Missing intermediate/unknown root is UntrustedIssuer; absent/malformed certificate material is CertificateInvalid. |
| TLS-Q5 | DEFERRED | OS stores, IP identities, mTLS, revocation and resumption remain outside the first profile. |
| TLS-Q6 | CLOSED for specification scope | Owner selected client/server/explicit trust and continuation, then required maintaining application time. The specification discloses author-selected API spelling, formats, algorithm bounds and NUL exclusion. That scope decision alone did not imply production implementation; the subsequent integration is recorded separately. |

**Implemented and validated on Windows/Linux**, including GC/no-GC and application verification time. Phase51 rev47 §2.32 owns the separate specification; the [TLS integration record](../status/net-tls-implementation.md) records final acceptance, resource/work measurements and their limits. Current-status clarification: 2026-12-01. The earlier native Windows spikes remain feasibility evidence only, not the production integration or a complete security review.

The earlier [Transport/authority delivery record](../status/net-transport-authority-delivery.md) identifies the 2026-11-29 feasibility snapshots and
scope. Artifact-local native reports are `target/net-next-contracts/tls-spike/REPORT.md` and
`CLOCK-REPORT.md`; the default-clock attempt remains beside the successful explicit-clock
configuration, with original provider sources unchanged and the official archive checksum.

## 6. Original acceptance planning (current requirements: TLS specification §7)

Use only local in-memory transports and loopback client/server fixtures with a fixed test CA,
matching/mismatching names, wrong CA, invalid signatures, expired/not-yet-valid certificates,
malformed PEM/DER, wrong private key, missing/unknown SNI and ALPN match/mismatch/absence.
Test data includes fixed verification times and no external roots, clock or DNS dependency.

Exercise one-byte reads, short native writes, record-boundary failure, truncated ciphertext,
missing close_notify, orderly EOF, preset cancellation, a stalled handshake, stalled record
and close-notify timeout under the original deadline. Confirm no unauthenticated stream is
returned, poisoned state rejects reuse and close/drop releases once. In-memory transport tests
must prove the engine does not extract TCP handles or bypass Transport.

Run GC/no-GC on Windows and Linux. Negative controls must demonstrate rejection disappears
when name/CA/ALPN verification is deliberately disabled, and EOF tests fail if truncation is
accepted. Link tests prove TCP-only programs contain no TLS dependency, and dependency cache
changes when configuration/version changes. Required gates and evidence follow ENG-5/ENG-6.1.
