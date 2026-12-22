# std.net: initialization, setup rollback and close errors

2026-11-29, observed HEAD `408f90fc` plus this uncommitted follow-up. The requested P1 commit is complete:
`408f90fc fix(net): detect network references through lexer tokens`. No push. This P2 work changes neither the public API nor
Phase 51 rev 39's normative rules; the phase remains Partial.

- **Winsock first use:** `InitOnceExecuteOnce` blocks competing initializers until the callback finishes. The callback returns failure
  on a failed `WSAStartup`, using its **direct return code**, not a stale `WSAGetLastError`. That caller receives the error without
  attempting a socket call; a later caller can retry. Successful initialization stays resident for the process lifetime.
- **Setup ownership:** `tn_net_wrap` consumes the raw socket on both success and failure. Allocation, event creation, nonblocking
  setup and non-inheritance configuration are checked; rollback closes acquired resources and reports the original error. Listener
  reuse/IPv6 options, TCP_NODELAY and POSIX SO_ERROR query failures are also checked. Internal disposal does not overwrite the
  stored primary failure if its own cleanup encounters an error.
- **Close:** the bridge captures native close errors while still releasing its event/wrapper. The TypedNative explicit close invalidates
  its owned handle before calling the bridge and returns `Err(NetError)` on failure; the consumed stream cannot be dropped twice.
  Drop continues to ignore the returned error. Native close is attempted once; Linux close is not retried because an error may already
  have released the descriptor. This does not claim delivery of buffered TCP data or successful kernel closure when the OS reports failure.

The synchronization/error rules follow Microsoft [InitOnceExecuteOnce](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-initonceexecuteonce)
and [WSAStartup](https://learn.microsoft.com/en-us/windows/win32/api/winsock2/nf-winsock2-wsastartup). The non-retry rule follows
the Linux [close documentation](https://man7.org/linux/man-pages/man2/close.2.html).

## Evidence

Test-only interposition in `net_faults.c` includes the production fragment without adding hooks or exports to production code. It
counts created/released sockets, events and wrapper allocations. Separate processes exercise first-use state without resetting
the production initializer. A barrier holds the first WSAStartup open while another caller attempts to enter.

Before the fixes, all four Windows groups failed: startup race, startup failure/retry, setup rollback and close errors. The TypedNative
integration separately printed `close-ok` for a socket deliberately invalidated by its test-only trusted C helper. After the fixes:

- Windows: runtime conformance **1/1**, injected failures **1/1** (four groups), driver integration **4/4**.
- Linux WSL2: newly cross-built current compiler and test binaries, runtime conformance **1/1**, injected failures **1/1** (setup/close),
  driver integration **4/4**. The wrapper test executes with GC and `--no-gc` on both hosts and proves explicit error versus silent drop.
- Setup injection covers allocation, event creation (Windows), F_GETFL (Linux), nonblocking mode, inheritance configuration and
  socket options across listen/connect/accept where applicable: **15 cases per host**, plus a primary-error/cleanup-error race-free case.
- Isolated Linux controls compiled the same fixture against the `408f90fc` bridge: setup and close both failed, exit 1, as required.
  The current bridge passed both. The validation command exits 0 only if those controls fail with exit 1.
- Current frozen compiler language corpus: **2357 passed, 0 failed**. This is the `tn test tests` gate; its existing warnings about
  ignored `expect-stdout` directives remain, and it does not replace a full Rust workspace test run.

150 latency samples per series, p99 in milliseconds:

| Host | Accept, signaled | Read, signaled | Read, polled |
|---|---:|---:|---:|
| Windows | 0.498 | 0.164 | 31.869 |
| Linux current cross-built harness | 0.090 | 0.083 | 20.110 |

Signaled tokens remain below 2 ms p99; polled tokens below the 40 ms test bound (20 ms OS slice plus scheduling allowance).
These measured results do not establish a hard real-time guarantee.

```yaml
spec_ref: "Phase 51 rev 39, frozen, sections 2.24/2.25; net-provider-design rev 5, draft"
files_changed:
  - path: crates/runtime-c/src/net.c
    why: "Synchronize startup, propagate native setup errors, own rollback and return close errors."
  - path: crates/resolve/src/std_net.tn
    why: "Forward explicit close failure after invalidating the consumed handle."
  - path: crates/runtime-c/tests/net_failures.rs
    why: "Compile and run isolated fault groups with Scratch and bounded process lifetimes."
  - path: crates/runtime-c/tests/net_faults.c
    why: "Inject native failures and startup interleavings; count exact resource acquisition/release."
  - path: crates/driver/tests/net.rs
    why: "Exercise close/drop failure end to end with GC and no-GC."
  - path: scripts/linux-probe.ps1
    why: "Include net_failures in the existing Linux runtime test selection."
  - path: docs/design/net-provider-design.md
    why: "Close the P2 findings while retaining the separate atomic non-inheritance limitation."
  - path: docs/status/net-p1-follow-up.md
    why: "Record its completed commit and link the subsequent P2 delivery without rewriting history."
  - path: docs/status/phase-51.md
    why: "Link actual resource-failure validation; no status classification or revision change."
  - path: AGENTS.md
    why: "Record mandatory current-compiler gap re-verification."
  - path: docs/status/net-p2-follow-up.md
    why: "Record evidence, scope and remaining limitations."
invariants_preserved:
  - "NetError stays closed; unmapped native codes use Other(i32)."
  - "Ownership transfers once; setup cleanup preserves its original error."
  - "Explicit close consumes the stream on success or failure; drop ignores errors."
  - "Blocking initialization remains inside the existing collector blocking bracket."
  - "TCP timeout/cancellation/partial-write regressions and p99 checks remain green."
  - "No DNS, UDP, split, native third-party library or frozen-C backend feature is added."
spec_gaps_found: []
tests_added:
  - "socket_setup_and_close_failures_preserve_errors_without_leaking: startup-race/startup-failure/setup/close groups"
  - "explicit_close_reports_native_failure_while_drop_ignores_it: GC and no-GC on Windows and Linux"
commands_run:
  - cmd: "cargo test -p runtime-c --test net_failures --offline -- --nocapture (before fix)"
    result: fail
    note: "Expected exit 101: all four Windows fault groups fail."
  - cmd: "cargo test -p driver --test net explicit_close_reports --offline -- --nocapture (before wrapper fix)"
    result: fail
    note: "Expected exit 101: close-ok instead of close-error."
  - cmd: "cargo test -p runtime-c --test net_failures --test net --offline -- --nocapture"
    result: pass
    note: "2 passed; current Windows conformance and injected failures."
  - cmd: "cargo test -p driver --test net --offline -- --nocapture"
    result: pass
    note: "4 passed; includes GC/no-GC close/drop and prior token-linking variants."
  - cmd: "cargo zigbuild -p driver --bin tn --test net -p runtime-c --test net_failures --target x86_64-unknown-linux-gnu --target-dir target/net-p2/linux --offline --message-format=json"
    result: pass
    note: "Current Linux compiler and all three test binaries; offline installed toolchain, 2 build jobs."
  - cmd: "WSL tn-linux: target/net-p2/run-cross.sh"
    result: pass
    note: "Current runtime conformance 1, fault test 1, driver network 4; all pass, including GC/no-GC."
  - cmd: "WSL clang current and 408f90fc baseline fault fixtures"
    result: pass
    note: "Current setup/close pass; both old-bridge controls exit 1 as required."
  - cmd: "cargo build -p driver -p codegen-c --offline"
    result: pass
    note: "Incremental-cache hard-link copy-fallback warnings; no build error."
  - cmd: "cargo check --workspace --all-targets --offline"
    result: pass
    note: "exit 0"
  - cmd: "cargo clippy --workspace --all-targets --all-features --offline -- -D warnings"
    result: pass
    note: "exit 0; incremental-cache copy-fallback warnings, no lint error."
  - cmd: "cargo fmt --all -- --check"
    result: pass
    note: "exit 0"
  - cmd: "target/net-p2/tn.exe test tests"
    result: pass
    note: "2357 passed, 0 failed."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "1071 asserted, 74 documented check-only, 0 pending; status views agree."
  - cmd: "python scripts/reverify_gaps.py --tn target/net-p2/tn.exe"
    result: pass
    note: "OPEN=3, DRIFT=0, REGRESSION=0, ok=219; no new closed-gap claim."
  - cmd: "python scripts/audit_consolidate.py"
    result: pass
    note: "61 phases, 762 gaps, 159 high, 194 root-cause mappings."
metrics_exceeded: []
open_risks:
  - "Atomic non-inheritance is still separate: N1 configures inheritance after creation."
  - "DNS/UDP/split and GC-during-network-wait coverage remain outside this delivery."
  - "No full Rust workspace test/nextest run is claimed."
  - "P2 changes remain uncommitted; only the requested preceding P1 delivery was committed."
```

Raw command output and exit files: `target/net-p2/`. Frozen Windows compiler:
`target/net-p2/tn.exe`, SHA256 `caef937da483daa55f3f6c435041e1c9931855f65fff4dfd7baebe1c2970e886`.
Current tested Linux compiler: `target/net-p2/linux/x86_64-unknown-linux-gnu/debug/tn`, SHA256
`d8d06bd5946a36c8507697e947b050b8aff97edf8b5e9603fe5eaffea56e2367`.
