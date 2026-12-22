# HTTP/2 handoff to filesystem and process work

Keep HTTP/2 in maintenance after the recovery, admission and interoperability
checks. Reopen for reproducible correctness, resource lifetime or interoperability
failures. No throughput target gates the transition to Phase 51.

## Windows and Linux matrix

See the [network report](network-matrix.md) for local results, including
the Linux VM setup and the scope of the native CI job. Set `TN_NET_OPT` to
`-O0` or `-O2` to select the optimization level for the driver commands below.

## Windows verification, 2026-12-13

The default h2spec 2.6.0 suite ran through the TLS adapter with Node 26.
Each row uses the same request paths and an isolated server per connection.

| Server | Memory | Passed | Skipped | Failed |
|---|---|---:|---:|---:|
| Blocking | GC | 146 | 0 | 0 |
| Async | GC | 146 | 0 | 0 |
| Blocking | --no-gc | 146 | 0 | 0 |
| Async | --no-gc | 146 | 0 | 0 |

Seven native HTTP/TLS tests passed. The worker benchmark was intentionally
excluded. Both driver integrations passed in both memory modes, including
19 server scenarios per mode and client recovery, saturation, cancellation
and deadline checks.

The suite exercises HTTP/2 and HPACK. The default suite does not certify
every RFC 9113 requirement or exercise the TLS certificate chain. Direct
Node interoperability tests cover TLS negotiation separately. Native wire
tests run at -O0 and -O2. The generated nghttp2 translation unit was
reproduced from the pinned 1.69.0 archive and compared byte for byte.
Keep [the generator patches](../../third_party/nghttp2/generate.cjs)
under review when upgrading. Stream history covers 64 recent odd IDs.
The upstream discard rules apply outside that range.

## File and multipart uploads

The managed client uses ALPN for direct HTTPS uploads in both modes.
The native framing test varies the two send windows independently. The
driver test uses an independent Node peer to verify the bytes, refusal
and restart, slow readers, early responses, cancellation and HTTP/1.1 fallback.
Only known-length regular files and in-memory parts are supported.

## Deferred work

- Before adding non-rewindable producers, block retries and redirects that
  would require replaying bytes already consumed.
- P1. Expose trailers when a consumer such as gRPC needs them.
- P1. Consider multiple sessions per origin when measurements show sustained
  saturation. Measure fairness before adding FIFO reservations. Current waiters
  compete for released slots and the queue has a fixed bound.
- P2. HTTP/2 proxies, connection coalescing, priorities, h2c and server push
  require a concrete consumer. HTTP/3 and QUIC belong to a separate project.
- Runtime. Track GC pacing, page indexing and allocation work separately.
  Compare on the same host using `scripts/bench_h2_load.cjs`.
- Linux. The workflow covers native framing, HPACK and flow control via
  `scripts/test_process_linux.py` and runs direct Node TLS peers.
  Its h2spec step uses a loopback TLS adapter and verifies the SHA-256
  pinned in the workflow for the v2.6.0 Linux archive.
  Direct h2spec connections without the adapter still require a TLS 1.3 peer.

## Regression commands

Use a freshly built tn executable and the repository TLS toolchain.
Set H2SPEC to the external executable and put Node.js on PATH.

    cargo test -p runtime-c --test http2 --test http_framing --test tls --test tls_configs --test tls_metrics
    cargo test -p driver --test tls https_http2 -- --test-threads=1
    cargo test -p driver --test tls http2_conformance -- --ignored --nocapture

The driver tests compile both GC modes. The Node.js peer tests use negotiated
TLS. The h2spec adapter copies raw bytes to a TLS 1.3 socket with ALPN h2.
It only connects to the fixture on loopback. Each h2spec connection starts a fresh serve_once process, isolating test deadlines.
The default h2spec suite checks
HTTP/2 framing and HPACK independently of certificate verification.
