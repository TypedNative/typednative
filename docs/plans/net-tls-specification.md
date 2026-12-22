# `std.net.tls` — blocking client/server TLS specification

> **Revision:** 8 · **Spec:** frozen contract
> **Implementation status:** Revision 8 adds explicit OCSP stapling. Revision 7 local CRL enforcement passed native TLS tests on Windows and Linux x64 and public HTTPS integration on Windows. Revision 6 was validated in the native TLS suite on Windows and Linux x64, and through the public HTTPS/WSS APIs on Windows. Revision 5 platform trust anchors passed the native TLS suite on Windows and a Linux x64 QEMU fixture using the bundled OpenSSL sources. Revision 4 per-handshake system time was validated on Windows in the native TLS suite and in synchronous and asynchronous HTTPS loopback tests with and without GC. Revision 3 IP references were validated on Windows in the native TLS suite and in HTTPS/WSS loopback tests. Revisions 1 and 2 were validated on Windows and Linux. The public loopback suite verifies mTLS and session resumption with synchronous and asynchronous transports, with and without GC. See the [revision 1 delivery record](../status/net-tls-implementation.md).
> **Owner:** Phase51 §2.32, rev47. This specification does not create or renumber a phase.
> **Sources:** [TLS design](../design/net-tls-design.md), [Transport/authority](../design/net-transport-authority-design.md),
> Phase51 §2.22–2.30, Phase50 §6.3, Phase40 rev17.

## 1. Scope and status

This contract specifies a blocking, certificate-authenticated TLS1.3 client and server over
`std.net.Transport<E>`. The application supplies certificates, trust roots, an expected DNS name or IP address,
ALPN preferences and verification time. TLS opens no socket and resolves no name. Obtaining
the underlying transport requires the existing authority; TLS cannot broaden its rights.

The first profile selected client/server with explicit trust roots, without automatic OS roots,
and on 2026-11-29 explicitly retained application-supplied verification time. Concrete constructor
spelling and resource bounds below are implementation-author decisions made explicit here.
`std.net.tls` is exported by the validated implementation. This frozen contract remains
the authority for implementation and verification; exporting the API alone is not acceptance.

Excluded: TLS1.2, DTLS/QUIC, externally provisioned PSKs, renegotiation, 0-RTT,
session serialization, automatic selection of OS trust stores, AIA and network fetching of certificates or status, delta and indirect CRLs,
application SNI callbacks, TLS split, async and HTTP/HTTPS. Revocation checks are explicit. Certificate, CRL and trust renewal and trustworthy current time are caller duties.

## 2. Configuration types and checked construction

<a id="TLS.2.1"></a>
`TlsConfigError` is closed: `InvalidInput`, `InvalidCertificate`, `InvalidPrivateKey`, `KeyMismatch`,
`Unsupported`, `ResourceLimit`, `EntropyUnavailable`, `Provider(i32)`. Native codes are diagnostic,
not portable predicates. No secret bytes appear in an error or diagnostic.

<a id="TLS.2.2"></a>
`VerificationTime.from_unix_seconds(i64): Result<VerificationTime,TlsConfigError>` constructs an
immutable verification instant, in UTC epoch seconds. The portable v1 range is **0..=32535215999**
(through 3000-12-31 23:59:59 UTC). Outside it is InvalidInput. The initial target set is Windows x64
and Linux x64; a port unable to represent/convert this range reports Unsupported before handshake.
The fixed instant is reused with the configuration. `VerificationTime.system_clock()` explicitly
selects the host UTC wall clock for a client or server configuration. Starting a handshake takes
one snapshot into that connection's TLS context, before certificate processing. Every path
candidate and peer identity in the handshake uses that snapshot. Creating or cloning a
configuration, or constructing an unstarted Task, does not sample the clock. Invalid or
unrepresentable system time fails the handshake with `TlsError.Provider(0)`. Monotonic
`Deadline` still governs I/O. Advancing the wall clock does not change an established stream.

A configuration with `system_clock()` rejects `resume = true` with `InvalidInput`.
Resuming a ticket would otherwise carry authentication obtained under an earlier instant.
Fixed-time configurations retain their session resumption rules.

<a id="TLS.2.3"></a>
`TrustStore.from_pem(read Slice<u8>)` and `from_der(read Slice<Slice<u8>>)` return
`Result<TrustStore,TlsConfigError>`. A store is nonempty, owning and immutable. Inputs are copied
and parsed completely: trailing PEM whitespace is accepted, unconsumed junk is not. DER entries
are exactly one certificate each. Trust entries must be CA certificates; a present keyUsage must
permit certificate signing. At most **256** certificates, **256 KiB** each, **16 MiB** total encoded
input. Duplicates are allowed and count against limits; they add no new trust.

`TrustStore.from_system(): Result<TrustStore,TlsConfigError>` snapshots the host's
configured trust anchors when explicitly called. A successful snapshot is nonempty and
immutable. Cloning retains the same snapshot. Custom stores use only their supplied roots.
Calling `from_system()` explicitly selects platform trust.

On Windows, the source is the current user's logical `ROOT` store, including its machine
roots. Keep Windows TLS EKU restrictions and apply locally available current-user and
machine `Disallowed` certificates to the verified path. This is an OpenSSL chain
built from captured platform material, with no online Windows chain service interaction.

On Linux, use the first present system PEM bundle from
`/etc/ssl/certs/ca-certificates.crt`, `/etc/pki/tls/certs/ca-bundle.crt`,
`/etc/ssl/ca-bundle.pem`, `/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem`
and `/etc/ssl/cert.pem`. Read only a regular file and preserve trust attributes
from trusted PEM blocks. Environment variables do not redirect this lookup.
A present unreadable, malformed or oversized bundle fails the snapshot.
Unsupported OSes and hosts without a configured source return `Unsupported`.

Snapshots accept CA anchors in the supported key profile. A trust anchor's
self-signature is not a chain signature. Limits are 4096 entries per store
collection, 256 KiB per entry and 16 MiB of encoded input per snapshot. Missing
or empty sources and snapshots without usable anchors fail explicitly. Trust
changes take effect when the application creates a new snapshot.

`TrustStore.with_required_crls(read Slice<Slice<u8>>)` creates a new trust snapshot
with direct, complete DER certificate revocation lists. Each list is one complete
DER object with ordered `thisUpdate` and `nextUpdate`, signed with RSA PKCS #1
or ECDSA using SHA-256 or SHA-384. Limits are 64 lists,
256 KiB per list, 8 MiB encoded total and 32,768 revoked entries across the lists.
One list per issuer distinguished name is accepted. Updating replaces the list set
for the new snapshot. Original trust sources and their platform restrictions are retained.

The policy requires issuer-appropriate CRLs for the verified certificate chain
under the OpenSSL full-chain profile, with signature, scope and freshness checked
at the handshake's verification instant. A revoked certificate yields
`CertificateRevoked`. Missing, stale or unauthenticated CRL material yields
`RevocationUnavailable` for an otherwise valid chain. Application supplies the
lists. Any client, server or routed mTLS configuration requiring CRLs rejects
`resume = true` with `InvalidInput`, so each authenticated connection rechecks revocation.

`TrustStore.with_required_stapled_ocsp()` creates a trust snapshot that requires
a valid OCSP staple for the server leaf in client handshakes. The existing roots,
platform restrictions and any required CRLs are retained. Staple verification
uses the issuer of the authenticated TLS leaf and permits a responder delegated by
that issuer. The staple must carry matching certificate status, a signature in
the supported profile and explicit `thisUpdate`, `producedAt` and `nextUpdate`
valid at the handshake instant. Single staples up to 32 KiB, four embedded
certificates and sixteen certificate statuses are supported. A signed revoked
status yields `CertificateRevoked`. Missing, unknown, unrelated, stale or
unauthenticated status yields `RevocationUnavailable`. Use this policy on TLS
clients. A configuration requiring a staple rejects session resumption.

`ServerIdentity.with_ocsp_staple(read Slice<u8>)` attaches a bounded DER
response to a new immutable identity. The identity and its attached response
move together with SNI selection and configuration publication. The server sends
the response when the client requests it. Applications supply the response and
replace it before expiry. Clients verify the signature and freshness independently.

<a id="TLS.2.4"></a>
`ServerIdentity.from_pem(read chain: Slice<u8>, read key: Slice<u8>)` and
`from_der(read chain: Slice<Slice<u8>>, read key: Slice<u8>)` return
`Result<ServerIdentity,TlsConfigError>`. The leaf is first, followed by candidate intermediates;
unused/cross-signed intermediate candidates are permitted and count against limits. Include **1..16**
certificates, each at most **256 KiB**, total encoded chain at most **1 MiB**. Private key input
is at most **64 KiB**. Parse the complete key and verify that it matches the leaf before success.
Required key containers are unencrypted PKCS#8 PrivateKeyInfo, PKCS#1 RSAPrivateKey and SEC1
ECPrivateKey with a supported named curve. Their PEM labels are respectively `PRIVATE KEY`,
`RSA PRIVATE KEY` and `EC PRIVATE KEY`; DER accepts exactly one corresponding complete object.
PEM accepts exactly one key block plus surrounding whitespace, not a valid prefix followed by junk.
The entire chain input is also consumed, not only its first certificate. Encrypted keys/password
callbacks and other recognized key containers (including OpenSSH/public-key containers and explicit
EC parameters) are Unsupported. Unknown/malformed key encodings are InvalidPrivateKey.
Empty constructor input is InvalidInput; exceeding a stated bound is ResourceLimit, checked before
parsing. Malformed chain/key is InvalidCertificate/InvalidPrivateKey; key mismatch is KeyMismatch;
recognized unsupported algorithms are Unsupported. Constructors do not use
an ambient clock to decide certificate validity. Each peer verifier uses its supplied time.

<a id="TLS.2.5"></a>
The configuration constructors are:

```text
TlsClientConfig.new(move roots: TrustStore, expected_dns_name: string,
                    at: VerificationTime, read alpn: Slice<Slice<u8>>)
    : Result<TlsClientConfig,TlsConfigError>
TlsServerConfig.new(move identity: ServerIdentity, at: VerificationTime,
                    read alpn: Slice<Slice<u8>>)
    : Result<TlsServerConfig,TlsConfigError>
```

They own snapshots of name/protocol bytes and consumed resources; no input borrow escapes.
`TrustStore`, `ServerIdentity`, `ClientIdentity`, both configurations and VerificationTime expose no mutable native
state or safe minting of unchecked state. Owning types have checked `clone(read self)` returning
their own `Result<...,TlsConfigError>`, preserving immutable contents on either outcome. On
constructor failure consumed arguments are released; caller-owned byte inputs remain caller-owned.

<a id="TLS.2.6"></a>
The supported certificate/key profile includes ECDSA P-256/P-384 and RSA **2048..4096** bits,
with SHA-256/SHA-384 certificate signatures and appropriate CA, server-auth or client-auth purpose constraints.
TLS1.3 ephemeral key exchange is required. Support `TLS_AES_128_GCM_SHA256`; implementations may
also enable standardized TLS1.3 AEAD suites and groups within this bounded key/profile policy,
and must document their configured list. No weak signature fallback, external PSKs or version downgrade.
Peer keys outside the profile fail authentication; inspect bounds before expensive verification.

### 2.9 Client certificates and session resumption

`ClientIdentity` has the same material constructors and ownership rules as `ServerIdentity`.
`TlsClientConfig.new_with_options` adds optional client identity and a resumption flag after ALPN.
`TlsServerConfig.new_with_options` adds optional client trust roots and a resumption flag after ALPN.
A server configured with client roots requires a client certificate, verifies the chain for the
TLS client purpose at the server configuration's explicit verification time, and reports missing
certificates as `CertificateInvalid`. DNS or IP reference checking applies to the server certificate.

Resumption is opt-in. Stateful server tickets expire after five minutes and are scoped to the
server configuration, with a cache of up to 256 sessions. A client configuration retains at most
one ticket, typically received while reading from the stream after the handshake. A new connection
may offer it once. An absent or rejected ticket falls back to a full handshake. Clones share cached
state. A newly constructed configuration starts with an empty cache. The provider uses its session
clock for ticket expiration. Resumption carries forward
the authentication of the original handshake. To change credentials, roots, or verification time,
construct a fresh configuration. Both stream types expose `session_reused()`. No session material
is serialized or exported. Application data is permitted only after handshake completion.

## 3. Identity, SNI and ALPN

<a id="TLS.3.1"></a>
Expected DNS input is an ASCII DNS name (IDNs supplied as A-labels), at most **253** bytes, labels
**1..63** letters/digits/hyphens, no initial/final hyphen. Reject NUL, wildcard, IP literal, empty
label, trailing dot, scheme, port or path with InvalidInput. Normalize ASCII letters to lowercase.
The same value is the certificate reference identity and SNI; no independent identity override.
`TlsClientConfig.new_for_domain` and `new_for_domain_with_options` take that ASCII
name from [`DomainName`](phase-51-os-filesystem-process-library.md#P51.2.47.idna).

Client verification requires the chain, trust anchor, signature, purpose/constraints and validity
at the supplied instant to pass. Match only certificate subjectAltName dNSName, **no Common Name
fallback**. A wildcard may occupy only the complete leftmost label and matches exactly one label,
following [RFC9525](https://www.rfc-editor.org/rfc/rfc9525.html). Permission to connect to an IP,
successful DNS resolution and matching SNI do not substitute for certificate authentication.

`TlsClientConfig.new_for_ip` and `new_for_ip_with_options` take a `SocketAddr` and
use only its binary IPv4 or IPv6 address as the reference. The client sends no SNI
for this reference. The certificate must contain an exact matching `iPAddress`
subjectAltName, using four bytes for IPv4 or sixteen bytes for IPv6. DNS SANs and CNs
do not match IP references. Ports, scope IDs and IPv6 presentation differences
do not affect identity matching. Failure maps to `NameMismatch` with the existing
chain/time precedence. See [RFC 9525 §6.4](https://www.rfc-editor.org/rfc/rfc9525.html#section-6.4).

<a id="TLS.3.2"></a>
A server has one identity. Missing SNI uses it. Supplied SNI must satisfy the DNS syntax above
and match that identity under the same SAN rule; otherwise the server fails UnrecognizedName.
SNI triggers no file/network lookup. Server time governs its provider operations but does not
replace the client's independent verification instant. Client authentication is controlled by §2.9.

A routed configuration created with `TlsServerConfig.new_routed` accepts up to
64 exact ASCII DNS names, using the A-label representation of `DomainName`.
Each name must be covered by the leaf SAN at construction. Names are normalized
and duplicates are invalid. The designated default is used for a ClientHello
with no SNI. For a named ClientHello, an exact entry is required. Each entry
carries a server identity and optional client roots, with shared ALPN and
verification-time policy. Selection happens before ticket lookup. The route
and published configuration scope the session cache, without a file or DNS
lookup in the callback. `TlsServerConfigSlot.new` and `replace` publish a fresh
owned configuration with an empty ticket cache, including when the same input is
republished. `snapshot` retains the complete current configuration under a read
lock. Established connections and handshakes already holding a snapshot continue
using it. Failure building a replacement leaves the current publication usable.
Applications can share the slot through owning clones.

<a id="TLS.3.3"></a>
ALPN lists contain ordered, distinct byte strings of **1..255** bytes, with total wire-vector size
at most **65535** bytes. In this initial profile an embedded NUL is InvalidInput, explicitly
excluding the part of RFC7301's opaque-byte space that the candidate provider's C-string API
cannot represent. Other nonzero octets are not interpreted as text. Never truncate at NUL.
An empty list disables ALPN for that role. A server selects its first configured protocol offered
by the client. A role configured with a nonempty list must obtain a permitted selection before
publishing its stream, otherwise NoApplicationProtocol. A client rejects an unoffered selection.
The peer may have locally completed before receiving that failure; no joint-success guarantee.
`negotiated_alpn(read self)` returns an owned optional byte array, with no inferred HTTP behavior.

## 4. Handshake, ownership and errors

<a id="TLS.4.1"></a>
`TlsError<E>` is closed: InvalidInput, InvalidState, TimedOut, Cancelled, CertificateInvalid,
UntrustedIssuer, NameMismatch, CertificateExpired, CertificateNotYetValid, CertificateRevoked,
RevocationUnavailable, UnrecognizedName,
NoApplicationProtocol, ProtocolError, UnexpectedEof, EntropyUnavailable, ResourceLimit,
Transport(E), Provider(i32). Keep E opaque: every underlying failure is Transport(E), including
an underlying timeout/cancellation. TimedOut/Cancelled are checks performed by TLS itself.
Provider retry codes, WouldBlock and Interrupted never escape.

<a id="TLS.4.2"></a>
```text
handshake_client_cancellable<T: Transport<E>,E>(move transport: T,
    read config: TlsClientConfig, read token: CancelToken, deadline: Deadline)
    : Result<TlsStream<T,E>,TlsError<E>>
handshake_server_cancellable<T: Transport<E>,E>(move transport: T,
    read config: TlsServerConfig, read token: CancelToken, deadline: Deadline)
    : Result<TlsStream<T,E>,TlsError<E>>
```

Both have plain and `_until(...,Deadline)` forms. Plain means never-deadline and unset token;
all forms share the same engine. On failure consume/release the transport, native state and
configuration snapshot, preserving the original error over cleanup errors. No partly authenticated
stream or recoverable raw transport escapes. On success the stream owns its transport/state
and required configuration snapshot; borrowed configuration may then be destroyed by the caller.

<a id="TLS.4.3"></a>
Check malformed local input first, then a preset token before an expired deadline. Accumulate
verification findings for the selected chain before classifying them: invalid chain/signature/
purpose/constraints precedes untrusted issuer, then expiration, not-yet-valid and name.
With required CRLs, an otherwise valid chain must have authenticated revocation coverage
before a revoked entry is treated as authoritative. Revocation failures precede ALPN.
Absent leaf/certificate material or malformed peer certificates are CertificateInvalid. A
well-formed peer chain that cannot establish a path to supplied trust is UntrustedIssuer, including
missing intermediates and unknown roots; it is not called an "unavailable chain" for this purpose.
Signature/purpose/constraint failures in a constructed path remain CertificateInvalid with the
precedence above. A provider failure to
complete its parser/verification is not relabeled as a successful lower-priority check. Runtime
I/O/protocol failures stop verification immediately and retain their own domain. No flag is cleared
to accept an invalid certificate. Peers cannot choose diagnostic precedence by sending application data.

<a id="TLS.4.4"></a>
Bound peer input to **1 MiB cumulative decoded initial-handshake bytes**, **16 certificates**,
**256 KiB per certificate**. Exceeding these is ResourceLimit, followed by release. Count before
allocating accumulated messages. Bound native record buffers to the TLS1.3 record limits;
document measured peak memory for the configured provider before delivery.
Check token/deadline between messages, before and after each bounded provider parse/verification
step, and before success publication. One provider step may parse/verify a complete chain within
the certificate/key limits above; it need not be preempted internally. This is an explicit CPU-work
limit, not a hard realtime verification SLA. Document the maximum work and measured stop latency
of such a step before delivery. A missing checkpoint must not be masked by claiming that every
handshake step performs network I/O.

## 5. Transport behavior and termination

<a id="TLS.5.1"></a>
`TlsStream<T,E>` implements `Transport<TlsError<E>>` and its inherited I/O protocols. All
internal reads/writes/flushes/retries share the original absolute Deadline and token. There is
no TCP-handle extraction or fresh name lookup. Positive counts are authenticated plaintext,
never ciphertext progress; a short native write is handled inside the record engine. A failed
write may already have advanced the peer's byte stream; errors do not promise zero transmission.
No retry of the same application data after failure is implied.

<a id="TLS.5.2"></a>
Every underlying I/O/flush/shutdown error, protocol failure or TLS-detected I/O stop poisons
the open stream. Subsequent I/O, flush and shutdown return InvalidState. Check this state
before empty-buffer/no-work/idempotence shortcuts; close/drop remain valid. An otherwise valid
empty read/write or no-work flush succeeds without another budget wait. There is no raw-transport
recovery or split API. Each stream has one exclusive active operation; concurrent shared use
of a context is forbidden. Moving between threads between completed operations may be supported
only when its underlying transport and provider permit it; no context is suspended across a call.

<a id="TLS.5.3"></a>
For a nonempty read, zero is orderly EOF only after peer `close_notify`. Raw EOF without that
authenticated alert is UnexpectedEof and poisons the stream; never accept silent truncation.
`shutdown_write_cancellable` irreversibly forbids application writes when it starts, sends
close_notify under the same budget, records completion, then shuts down underlying output.
Any failure poisons the stream, including underlying shutdown failure after the alert. Reads
may continue after full success; successful repeats return Ok only if the stream remains valid.

`close(move self)` releases state and calls consuming underlying close, reporting its error as
Transport(E), on every path. It performs no protocol I/O and promises no graceful delivery.
Drop releases without waiting for a peer or alert. Explicit destructor calls retain Phase50 rev114's
trusted boundary. Keys and native secret temporaries are wiped by a non-elidable operation before
release; caller-owned source buffers are the caller's responsibility. GC/no-GC release is exactly once.

## 6. Provider/time/native-dependency requirements

<a id="TLS.6.1"></a>
Use the supplied time for chain building and parent selection, not just final validity flags.
Concurrent connections and nested native calls with different timestamps must be isolated.
No mutable process-global timestamp, global runtime clock switch or OS-clock fallback is allowed.
An implementation may bind a private per-thread scoped context around every synchronous provider
entry, saving/restoring nested scopes on every return. No worker, async continuation or unbound
callback may perform verification outside that scope. A missing scope is an internal invariant
failure, never an excuse to substitute system time. A port using such a mechanism must test nested
actual verification and concurrent actual handshakes, not only reads of a thread-local variable.

<a id="TLS.6.2"></a>
TLS state cannot keep pointers to movable TypedNative objects or caller stack/GC buffers beyond
a synchronous call. Use scoped synchronous BIO callbacks and owned native buffers; do not pin
the language implementation implicitly. Provider callbacks are internal, not a user callback API.
Use the OS CSPRNG; entropy/init failures are reported, with no deterministic production fallback.
Global provider synchronization/init state is allowed; it contains no connection verification time.
Blocking provider work respects the collector bracket and does not prevent collection while waiting.

<a id="TLS.6.3"></a>
TLS is a separate lazy native dependency: a TCP-only program must not build/link it. Before
implementation, pin a supported release plus transitive sources, checksum, build configuration,
licenses/notices and an offline update procedure. Cache keys include all source/configuration,
target/compiler/flags and dependency inputs. No build/run-time download. Standard-library code
must own dependency activation consistently through imported/aliased/re-exported modules;
spelling trivia must not alter it. LLVM is the development backend; C remains frozen.

Informational implementation note (2026-12-01): Mbed TLS **4.1.2** was an earlier feasibility
candidate and was not adopted. The validated implementation uses pinned OpenSSL **3.5.9**,
with offline provider build/cache and semantic module activation; see the
[implementation record](../status/net-tls-implementation.md). This provider selection changes
none of the public behavior or native-dependency requirements above.

## 7. Acceptance and traceability

| Contract | Required evidence before an implementation claim |
|---|---|
| TLS.2 | Exact parse/rejection limits, matching/mismatching keys, malformed/trailing input, immutable clones, failure cleanup, timestamp conversion bounds on Windows/Linux. |
| TLS.2.9 | The native engine tests cover required client certificates, client purpose and validity. The [public loopback fixture](../../crates/driver/tests/tls_fixtures/mutual_resume.tn) covers a missing client certificate, a resumed handshake, and a full handshake after a change of server configuration on both transport APIs. |
| TLS.3 | Correct SAN/name, CN-only rejection, wildcard/IDN boundaries, wrong CA, SNI absent/unknown, ALPN bytes/NUL/duplicates/overflow/no common protocol. |
| TLS.4 | Client/server, no unauthenticated escape, chain/time/purpose/error precedence, peer resource limits, cancellation with buffered input and allocation/init faults. |
| TLS.5 | One-byte/short I/O, original budgets, stopped record poison, plaintext counts, raw EOF vs close_notify, irreversible failed shutdown, consuming close errors, exact GC/no-GC release. |
| TLS.6 | In-memory Transport plus loopback, concurrent/nested different verification times and chain choices, no unscoped fallback, secret cleanup, native dependency cache/link isolation. |

Require deterministic local certificates/time/DNS-free tests, failing-before negative controls,
Windows/Linux execution, applicable ENG-5 gates, ledger replay, source hashes and ENG-6.1 delivery.
The earlier feasibility probes cover only a subset of TLS.3/5/6 on Windows. The separate
[implementation record](../status/net-tls-implementation.md) identifies current library tests,
source snapshots, final acceptance results and retained intermediate snapshots; feasibility probes alone do not establish conformance.
