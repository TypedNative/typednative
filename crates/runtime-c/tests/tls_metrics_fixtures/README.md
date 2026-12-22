TLS.4.4 native metrics acceptance

`cargo test -p runtime-c --test tls_metrics -- --nocapture` builds the checked,
pinned production OpenSSL 3.5.9 at optimization 0 through `tls_provider::build`.
On Windows first dot-source `target/tls-implementation/native_env.ps1`.
The harness uses C11, `-O2 -Wall -Wextra -Werror`, and a 120-second process limit.
No network, downloads, installed-provider fallback, or production source edits.

Fixtures are TEST ONLY, generated once with Python cryptography. The unencrypted
RSA-4096 private key is public test material, reused by the root and all 16 peer
certificates to keep this fixture compact. Never use it outside tests. Distinct
subjects and serials form a root, 15 intermediates, and a SAN-localhost server
leaf. Certificates use SHA-256, CA/key usage constraints, and fixed validity
2024-01-01 through 2026-12-31. Verification supplies 2025-01-01, independently
of the host date. The root is explicit trust; only the other 16 are sent.
The existing engine fixtures supply the normal and 102797-byte DER cases.

Allocator callbacks are installed before OpenSSL initialization in this isolated
test executable. Native malloc/calloc/free calls are redirected only in rendered
scratch C. Aligned headers track requested live bytes and allocation counts in
separate native/provider domains; header overhead, allocator fragmentation,
stack/static storage, OS allocations, and RSS are excluded. Realloc uses an
allocate/copy/free implementation (including its temporary overlap in the peak)
and preserves the old allocation on OOM. Overflow, alignment, and realloc OOM
semantics have executable checks. The counters are locked, though measurement
cases are deliberately serial. No production allocator/clock configuration is
changed. A scratch-only omitted-release negative control must fail the zero-live
assertion before the real suite runs.

Each case warms provider/algorithm caches, then runs four full handshakes,
bidirectional authenticated data, close, and owning release. Every iteration
must return to exactly the same live bytes AND allocation count in both domains;
native ownership returns to zero. Failure/cancellation cases get their own warm
and balanced repeat. Cold initialization and per-case peaks are reported.
Client/server handshake/read/write calls report maxima and GC bracket counts;
rejected/no-work calls can have no bracket. Full-chain X509 runs per step and
observed handshake bytes/certificate counts describe actual work.

QPC on Windows and CLOCK_MONOTONIC on POSIX measure elapsed time around each
export, including scheduling and instrumentation. Cancellation timing starts
when the simulated native token first returns set at a real engine checkpoint,
and ends on the Cancelled return. This is measured checkpoint-detection-to-return
latency, not arbitrary asynchronous signal-to-return latency. The buffered valid
flight tests stop before certificate verification or at CertificateVerify without
further transport input; their callback/verification counters are printed.
One bounded step can verify a full chain. The static policy limits are 1 MiB
decoded handshake, 16 peer certs, 256 KiB per cert, RSA at most 4096 bits,
16645-byte records and 16384-byte plaintext. These samples do not saturate all
size limits together and do not establish a hard realtime or universal memory SLA.

Set `TN_TLS_METRICS_EVIDENCE` to retain evidence in an explicit directory, for
example an absolute runtime path to `target/tls-implementation`. Relative paths
resolve against the test process's working directory. With no override, evidence
uses `Scratch`'s `evidence` subdirectory and is removed with the test scratch
guard; metrics are still printed with `--nocapture`. No build-host path is used
to choose the evidence directory, including when a Windows-built test runs on
Linux. Retained files include `metrics*.log`, `metrics-source.c` and
`metrics-engine-source.c` (contain public test keys).
Delivery also records SHA-256 input/archive hashes in
`metrics-sources.sha256` and an evidence README. Native Windows measurements do
not imply a Linux execution or whole-workspace gate.
