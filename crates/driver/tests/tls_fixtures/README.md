# Public TLS acceptance fixtures

Contract: `docs/plans/net-tls-specification.md` revision 1, Phase51 §2.32.
These are test-only certificates and private keys. No test uses OS roots, DNS,
external servers, the system verification clock, or a native/provider test hook.

The root and leaf use ECDSA P-256/SHA-256, serials 100/101, with fixed validity
2024-01-01 00:00:00 UTC through 2026-01-01 00:00:00 UTC. The leaf is serverAuth,
not a CA. Its SANs are `localhost`, `test.local`, `*.wild.test`, and
`xn--bcher-kva.test`. The unrelated CA has serial 102. Private keys are PKCS#8.

The success timestamp is **1735689600** (2025-01-01 UTC), independently of the
host clock. Rejections use **1703980800** (2023-12-31, not yet valid) and
**1767312000** (2026-01-02, expired). Constructors must still accept the expired
fixture on a current host: validity is the authenticating client's decision.

`tls.rs` injects PEM literals into `common.tn` and assembles the other sources.
Named owning strings supply constructor bytes; ALPN uses named arrays of views,
so input owners remain alive through construction in both GC modes.

Coverage:

- Configuration: timestamp endpoints/out-of-range, empty/malformed PEM/key,
  non-CA trust input, key mismatch, checked resource/config clones, DNS syntax,
  uppercase normalization, empty/duplicate/NUL/256-byte ALPN, both roles.
- In-memory Transport: all three handshake forms on both roles, opaque underlying
  timeout/cancellation/marker errors, preset cancellation before expired deadline,
  no I/O after a preset stop, exactly one observable transport Drop. Cleanup error
  cannot replace the original error.
- Owning-error Transport: the marker owns an Array and an observable Drop. Both
  roles must preserve its marker and bytes and release it exactly once.
- Loopback: separate single-threaded TN server/client programs, ephemeral port
  published and flushed by the server, numeric client connect, one-byte ciphertext
  Transport in both directions, generic plaintext operations, server-preference
  ALPN, configuration lifetime ending before stream use, orderly close_notify,
  consuming close without close_notify, poison before empty/no-work shortcuts,
  repeated graceful shutdown, and no-work flush with a preset token.
- Mutual TLS and resumption: the public TCP APIs exercise an absent client
  certificate, a full authenticated handshake, a resumed handshake using the same
  configurations, and a full handshake against a fresh server configuration.
  Both peers check `session_reused()` and exchange data in the synchronous and
  asynchronous variants with and without GC. The test reuses the engine PEM fixtures.
- Authentication: application time valid/expired/not-yet-valid, wrong root,
  unknown SNI, and no common ALPN. Only the client authenticates; server local
  success is not asserted for a client-side authentication rejection.

Each runtime case has GC and `--no-gc` tests. Every generated source is also
checked in both modes without native linking by
`all_public_sources_typecheck_before_native_linking`. Rust orchestrates all
processes using Scratch, file-backed output, bounded waits, and kill/reap guards.
No TN threading or raw socket access is needed. The one-byte owner uses Array.pop
for consuming close instead of requiring partial field moves.

Run after the compiler/provider build is ready:

```powershell
cargo build -p driver
cargo test -p driver --test tls all_public_sources_typecheck_before_native_linking -- --nocapture
cargo test -p driver --test tls -- --test-threads=1
```

## Baseline evidence (2026-11-30)

`target/tls-implementation/public-evidence/baseline-missing-module.log`: archived initial six-test matrix run against
`target/net-next-contracts/tn-latest.exe`, SHA256
`89e4868bac8ab63b1d1dbf50243f44963aa7ee8b3a1229550bec99f15040c596`.
Exit 101, 0 passed / 6 failed, E0201/E0202 for missing `std.net.tls`.
The matrix was subsequently expanded; this is intentionally a pre-integration
baseline, not a result for the final source snapshot.

`target/tls-implementation/public-evidence/config-runtime.log`: intermediate configuration run, exit 101: GC compiler
build exceeded 180 seconds during provider integration; no-GC exposed fixture
Array<Slice> retention errors, subsequently replaced by named arrays of views.
This is not a runtime acceptance result for the corrected fixtures.

`target/tls-implementation/public-evidence/typecheck.log` records the attempted check during the missing-file stage.
`target/tls-implementation/public-evidence/rebuild.log` records the final rebuild attempt (exit 101): the in-flight OpenSSL
builder references missing Rust functions `tool`, `make_tool`, and
`compile_args_for`. The compiler could not be refreshed after the wrapper fixes.
The compiler is being rebuilt
concurrently with the wrapper/provider; use its actual diagnostics rather than
assuming a native implementation exists. No runtime success is claimed here.

The fixed certificates were independently parsed using Python cryptography 47:
CA signature verified, server key matched, other key/CA differed, exact SANs and
all three timestamps checked. Rust source metadata compilation and rustfmt pass.
Targeted Clippy passed before the final process-tree/owning-error additions;
provider-source migration currently blocks a fresh Cargo dependency build.

```yaml
spec_ref: "net-tls-specification.md rev 1, frozen; Phase51 section 2.32"
files_changed:
  - path: crates/driver/tests/tls.rs
    why: Public API, generic Transport, subprocess orchestration and GC matrix
  - path: crates/driver/tests/tls_fixtures/
    why: Deterministic TN programs, fixed local certificates/keys, baseline evidence
invariants_preserved:
  - No changes to stdlib, pipeline, native C, specifications or status banners
  - No trusted test workaround or weakened authentication switch
  - No commit or push
spec_gaps_found: []
tests_added:
  - 21 Rust tests, including 34 generated-source typechecks
commands_run:
  - cmd: Frozen-compiler cargo test -p driver --test tls -- --test-threads=1
    result: fail
    note: Initial six tests fail for missing TLS module; baseline archived
  - cmd: cargo test -p driver --test tls checked_configuration -- --test-threads=1
    result: fail
    note: Intermediate provider build timeout and subsequently corrected fixture retention errors
  - cmd: cargo test -p driver --test tls all_public_sources_typecheck_before_native_linking -- --nocapture
    result: fail
    note: Latest log carries the actual concurrent-integration build/check diagnostics
  - cmd: cargo build -p driver
    result: fail
    note: Final attempt E0425 in migrating provider builder; rebuild.log
  - cmd: rustfmt --edition 2024 --check crates/driver/tests/tls.rs
    result: pass
  - cmd: rustc --edition 2024 --test --emit=metadata (existing test_support rlib)
    result: pass
    note: Checks final Rust harness without rebuilding the migrating provider dependency
metrics_exceeded: []
open_risks:
  - Native integration and final TypedNative checks still pending; no runtime conformance claim
  - Windows runtime and Linux execution still required
  - In-memory successful TLS pair, fault injection and native parse/peer/time limits belong to broader integration/native validation
  - Full ENG-5 workspace gates and ledger replay remain with the implementation owner
```

## Integration check — 2026-11-30

The fresh `all_public_sources_typecheck_before_native_linking` matrix passed: 17 generated programs checked in both GC modes, exit 0 (134.68 seconds), after the consuming-close/owning-error/inherent-method corrections. Evidence: `target/tls-implementation/public-typecheck.log/.exit`. This checks the full public source matrix; native runtime acceptance is still pending. The checked compiler is archived as `target/tls-implementation/tn-typechecked.exe`.
