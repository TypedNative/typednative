# Transport and attenuated network authority

> Design record, revision 2, 2026-11-29. **Not normative.** Owner authorized continuation; NTA-D1–D10 are adopted by Phase51 rev45. Implementation is present; acceptance evidence is recorded separately.
> Requested order: reconcile listener documentation → Transport → authority → TLS.
> Phase51 rev44 owns the listener correction; rev45 owns Transport and authority.

## 1. Intent, scope and prior rules

Let libraries consume a connected byte stream without depending on TCP, then let the entry
delegate only the network operations and numeric endpoints a component needs. TLS is now an
implemented consumer; its separate [design](net-tls-design.md) and
[delivery record](../status/net-tls-implementation.md) cover client/server integration and acceptance.
The original owner selection was 2026-11-29. The blocking API and its existing callers are preserved.

Retain Phase 51 §2.22–2.28 (absolute deadlines, tokens, TCP, UDP, split, bounded DNS),
Phase 50 §6.3 (`core.io` owns the I/O protocols), Phase 24 §5.1/5.5 (nominal interfaces,
composition, generic static dispatch), Phase 40 (trusted boundaries), and the network
design's NET-D7/D8/D10/D13. No changes to language syntax, interface dispatch or ownership.

Excluded: an executor, async/event APIs, interruptible `getaddrinfo`, CIDR rules, hostname
allow-lists, revocation of already delegated capabilities, remote-peer filters on listeners,
UDP-connected streams, multicast, Unix sockets, socket passing, HTTP and HTTPS.

## 2. Approaches and proposed choice

| Approach | Trade-off | Proposed disposition |
|---|---|---|
| Generic `Transport<E>` composed with existing I/O protocols; attenuate the existing `NetAuthority` | Preserves TCP error types and callers; TLS can report authentication failures separately. Requires checking every authority entry point. | Recommended. |
| TCP-only interface returning `NetError`, separate restricted-authority wrapper | Smaller first interface but loses TLS error meaning or grows the closed network enum; any caller retaining the root authority bypasses the wrapper. | Reject. |
| Dynamic transport registry plus a new network broker | Adds dispatch, allocation and a runtime service absent from this blocking library. | Defer until a demonstrated runtime need. |

These are the author's proposed implementation choices, not additional owner decisions.

## 3. Transport contract (proposed)

Stable decision **NTA-D1**: `std.net.Transport<E>` extends `core.io.Reader<E>`,
`Writer<E>` and `Flush<E>`. Its additional slots are:

```text
read_cancellable(write self, write buffer: Slice<u8>, read token: CancelToken, deadline: Deadline): Result<usize, E>
write_cancellable(write self, read data: Slice<u8>, read token: CancelToken, deadline: Deadline): Result<usize, E>
flush_cancellable(write self, read token: CancelToken, deadline: Deadline): Result<void, E>
shutdown_write_cancellable(write self, read token: CancelToken, deadline: Deadline): Result<void, E>
close(move self): Result<void, E>
```

The interface uses whole receivers, not receiver field paths. Implementations explicitly
provide nominal conformance; existing inherent TCP method names and signatures remain.
First implementation: `TcpStream implements Transport<NetError>`. No requirement on the
one-directional split halves or datagram sockets. No interface-value boxing is necessary.

**NTA-D2 — budgets and completion.** One absolute deadline covers every internal read,
write and retry. No helper restarts the budget. `Deadline.never()` and a fresh unset token
give plain operation semantics. Deadline-only concrete helpers remain conveniences over
the same implementation. A pending operation checks token/deadline before starting new
I/O; if both already apply, cancellation wins. It never reports a stopped operation as EOF.
Empty reads/writes return `Ok(0)` without I/O, retaining the existing TCP convention.
These empty/no-work/idempotence shortcuts apply only to an otherwise valid operation:
the implementation's terminal-state checks take precedence. They bypass a budget wait,
never InvalidState on a poisoned/closed stream or a write on a shut-down direction.
For a nonempty buffer, `Ok(0)` on read means authenticated/transport-defined orderly EOF;
write on nonempty data either makes progress or fails. Short positive counts are valid.

**NTA-D3 — shutdown and close.** `shutdown_write_cancellable` completes the write-side
protocol, disallows further application writes and remains idempotent after success;
reads remain possible. TCP delegates to its existing idempotent `shutdown_write` after
checking the call budget. TLS sends `close_notify` under that budget. `flush_cancellable`
settles local buffered output; TCP has none and performs no network wait. A no-work flush
or already completed shutdown succeeds without another token/deadline wait.
`close(move self)` consumes the resource on either result, releases exactly once, and
reports release errors. It does not perform graceful protocol I/O or promise delivery.
Drop releases resources without blocking for a handshake, drain or peer acknowledgement.
Graceful shutdown is explicit; the existing TCP graceful helper keeps its contract.

**NTA-D4 — recovery is transport-specific.** Transport does not promise retryability after
timeout, cancellation or protocol failure. TCP keeps §2.25 item5. TLS may become unusable
after partial record progress, as specified in its design. A generic algorithm propagates
the implementation's error; it cannot silently retry a possibly advanced record.

## 4. Authority contract (proposed)

**NTA-D5 — monotonic attenuation.** Keep `NetAuthority` as the capability type.
`ProcessContext.net` starts unrestricted. A proposed `restrict(read self, read rules:
NetRestrictions): Result<NetAuthority, NetError>` creates a new independent value whose
permission is the intersection of its parent and the requested rules. It never mutates
the parent and cannot recover a less restricted ancestor. Empty permissions deny all.
Further restriction adds an immutable conjunct; alternatives within one operation's
endpoint list form a union. Store owned snapshots, never borrowed caller lists.
No public constructor, field mutation or serialization can mint authority in safe code.
Retain `@trusted_access` construction/representation protection on the existing type.

**NTA-D6 — operation rights.** `NetRestrictions` contains explicit independent rights for
`connect`, `listen`, `resolve`, `udp_bind` and `udp_send`; omitted rights are denied.
Connect-only and listen-only delegation are therefore possible without also granting DNS
or UDP. A caller needing DNS explicitly grants `resolve`. There is no ambient name lookup.
`resolve` may return any numeric results and never authorizes their use. DNS queries themselves
are permitted only by that explicit right; endpoint rules are not a DNS-query sandbox.

**NTA-D7 — numeric rules.** Each of connect/listen/udp_bind/udp_send has an endpoint list.
An endpoint rule identifies an exact IP address and IPv6 scope plus an inclusive `u16`
port range. Constructors validate `first <= last`, known families and canonical address
storage; malformed rules return `InvalidInput`. No textual-prefix or hostname matching.
V4 requires zero unused address bytes and scope; V6 includes the exact scope.
Normalize IPv4-mapped V6 to V4 for policy comparison (mapped scope must be zero), while
retaining the original validated address for the OS call. No other IPv6 translation prefix
is automatically treated as IPv4. Port zero is not a destination grant.

**NTA-D8 — enforce at use.** Every connect variant checks the complete parent-policy
intersection on the validated final numeric endpoint immediately before the shared connect
helper can create a socket. Every listen/options and UDP bind/options variant checks its
operation and local endpoint before creation/bind. Denial is `PermissionDenied`, before
native resource creation; malformed endpoints/rules are `InvalidInput`. All DNS results,
fallbacks and subsequent connection attempts are individually rechecked. SNI, certificate
names, cached resolution and a previous successful connection cannot grant an endpoint.
The checked numeric value is the value passed to the native call; no second resolution.
No new hostname-connect helper is needed in this increment.

**NTA-D9 — bind scope.** A wildcard rule is an explicit grant to bind all local addresses
of that family, never implied by an exact loopback or interface address. An IPv6 dual-stack
wildcard also requires an explicit IPv4 wildcard grant for the same port; otherwise deny,
or the caller explicitly chooses `v6_only`. A restricted bind rejects port zero with
`PermissionDenied`: the OS must not choose a port outside the grant. The unrestricted root
retains ephemeral binds. Granting a listener grants acceptance of any peer on that local
endpoint, and replying on accepted streams; it is not a remote-address filter.

For listen/udp_bind only, a wildcard rule matches any concrete local address in its family
with an allowed port (V6 scope zero means the all-interface wildcard; concrete scoped rules
still require exact scope). A concrete rule never matches a requested wildcard. For a
dual-stack IPv6 wildcard request, **each** retained policy conjunct must independently allow
both the IPv6 wildcard and the IPv4 wildcard at that port; a broad parent does not replace
a missing child grant. For connect/udp_send there are no wildcard grants: rules match exact
normalized destinations only. A wildcard destination rule is InvalidInput. Apply these
per-operation predicates first, then intersect their Boolean results across all ancestors;
do not intersect stored address records by literal equality.

**NTA-D10 — UDP cannot bypass attenuation.** A returned restricted UDP socket retains
an owned snapshot of the authority's udp_send policy and checks every send variant's
numeric destination immediately before send. Binding does not grant arbitrary send rights.
Receiving/replying does not automatically authorize the sender's endpoint. A socket delegated
to another component is itself a capability with its captured rights. TCP streams and listeners
similarly keep their granted operation after the originating authority value is dropped;
attenuation is not retroactive revocation. No global mutable policy registry is introduced.

## 5. Interaction and conformance matrix

| Area | Cases required before adoption/delivery |
|---|---|
| Interface | Generic function over `Transport<E>` works with TCP and an in-memory fake; inherited Reader/Writer/Flush work; missing slot/wrong receiver rejects; consuming close prevents reuse. |
| Budget | Preset token; expired deadline; partial transfer; repeated short writes with one deadline; empty buffer; idempotent shutdown; close error still consumes; GC/no-GC. |
| Delegation | Root unchanged; empty deny-all; connect-only cannot listen/resolve/bind; listen-only cannot connect; repeated restrictions cannot broaden; changing/dropping input rules does not alter the child. |
| Numeric policy | Allowed/denied exact IP and port; range boundaries; malformed representation; distinct IPv6 scopes; mapped V6 parity; no shorthand/numeric-alias loophole. |
| DNS | Fake lookup changes from allowed to denied address; mixed results; cached result; connect attempt checks each numeric result, even when resolution used another authority. |
| Binds | Both listen APIs and UDP bind APIs; loopback vs wildcard; IPv6 dual-stack wildcard vs v6-only; restricted port zero; root ephemeral bind unchanged. |
| UDP | All send variants deny unauthorized peer after an allowed bind; no implicit reply grant; policy survives parent and rule storage destruction. |
| Trust boundary | Safe code cannot construct/change authority or extract native handles; denied operations allocate no native socket. Use fault/counter hooks for deterministic proof. |

No external DNS or public-network dependency. Run Windows and Linux loopback/native suites,
language fixtures, applicable ENG-5 gates and ledger probes. Do not change compiler ownership
or tuple semantics to implement this API; avoid consuming tuple unpack (the existing open gaps).

Independent builder review identified opaque-error classification, irreversible TLS shutdown,
wildcard policy algebra and bounded peer work; the companion TLS draft and NTA-D9 now state
those choices explicitly. Follow-up review clarified terminal-state precedence over no-work
shortcuts. This review checks coherence, not normative acceptance or implementation conformance.

## 6. Decision matrix and readiness

| IDs | State | Source / resolution criterion |
|---|---|---|
| NTA-D1–D4 | CLOSED; Phase51 rev45 | NET-D13 refined to generic error and budgeted protocol shutdown, immediate consuming release. Owner reviews this concrete surface before Phase51 promotion. |
| NTA-D5–D10 | CLOSED; Phase51 rev45 | NET-D7 refined to monotonic operation/endpoint rules, DNS-at-use enforcement and UDP retention. Owner reviews the complete attenuation boundary. |
| Representation/cache | INTERNAL | Owned immutable snapshots and exact once-release are required; representation may vary without semantic differences. |
| CIDR/peer filtering/revocation | DEFERRED | Exact endpoints/port ranges are complete without them; no silent permission widening. |
| Interruptible resolver | DEFERRED | Retain Phase51 §2.28: active cancelled lookup occupies its worker until `getaddrinfo` returns; no fifth worker. |

**READY and adopted for Transport/authority:** owner continuation authorized implementation;
Phase51 rev45 is normative. The library and immutable native policy are implemented and focused
Windows/Linux conformance passes. Final full-gate evidence belongs in the delivery record, not
this design. TLS follows its separate specification; resolver interruption/async remain deferred.
