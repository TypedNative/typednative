# std.net: bounded DNS design, split concurrency and TCP validation

2026-11-29, observed HEAD `2717f420` plus existing uncommitted network work. This follow-up implements validation corrections to
Phase 51 rev 39; it does **not** implement DNS, UDP or `split`, change frozen normative rules, commit or publish anything.

Historical snapshot: this delivery was subsequently committed as `bb9ce929`. Its then-open whitespace fragment-detection finding is
addressed by the [P1 follow-up](net-p1-follow-up.md); the results and open-risk inventory below describe the original snapshot.

The non-normative [network design revision 5](../design/net-provider-design.md) now specifies:

- N5: at most 4 resolver workers and 16 queued jobs; admission uses the caller's original deadline/token. Abandoning an active
  result does not free its worker slot. Late results have owned native state and exactly-once cleanup. Saturation waits rather
  than spawning overflow threads. Fake-resolver saturation and lifetime cases are required before implementation.
- N4: one shared connection state, one reader and one writer. Windows has one persistent event mask and a shared readiness
  dispatcher with direction-specific wake events; no mutex spans a wait and neither half can consume the other's notification.
  Linux uses independent directional polls. Half ownership, shutdown, final release and adversarial acceptance cases are described.
- Current versus planned behavior is separated. N0 is complete; the module-load linking rule was superseded by rev 39;
  the E9003 guard exists; a separate C fragment needs exported runtime helpers. The substring detector's whitespace bug remains open.

The new C regressions first failed against the previous bridge (`target/net-follow-up/red-bounded.log`): a 30 ms second read
returned `Cancelled` after 251 ms instead of timing out, ready reads consumed bytes despite preset cancellation, ready writes sent
bytes despite preset cancellation, and an expired read consumed data. The harness then hit its new 45 s bound instead of hanging CI.

The bridge now enumerates/resets Windows network events and checks wait failures; FD_CONNECT errors are consumed at that same
boundary. It checks the token and deadline before connection/I/O side effects and between send chunks, preserving an accepted
write prefix. POSIX EINTR returns to the absolute-deadline calculation instead of restarting a relative timeout.

Final loopback suite: **zero failures on Windows and Linux (WSL2 `tn-linux`)**. Each latency series has 150 samples; all values below
are milliseconds. Signaled tokens require p99 < 2 ms; polled tokens require p99 < 40 ms, allowing scheduling overhead beyond the
20 ms OS wait slice. These are measured host results, not hard real-time guarantees.

| Host | Accept, signaled p99 | Read, signaled p99 | Read, polled p99 |
|---|---:|---:|---:|
| Windows | 0.140 | 0.174 | 33.341 |
| WSL2 Linux | 0.107 | 0.087 | 20.093 |

The Linux suite additionally interrupts `poll` repeatedly with SIGUSR1. The current implementation respects its 30 ms budget.
A separately compiled negative control restored the old EINTR retry and failed at **285.3 ms**, exit 1; production sources were
not mutated for that control. Raw results: `target/net-follow-up/windows-final.log` and `linux-final.log` (the latter deliberately
includes the expected negative-control failure, followed by `negative_control_exit=1`; the overall validation command exits 0).

```yaml
spec_ref: "Phase 51 rev 39, frozen; net-provider-design rev 5, non-normative proposals"
files_changed:
  - path: docs/design/net-provider-design.md
    why: "Bound DNS admission/lifetime, design split concurrency and reconcile stale plan text."
  - path: docs/design/README.md
    why: "Update the canonical design index to revision 5 and distinguish implementation from proposals."
  - path: crates/runtime-c/src/net.c
    why: "Consume Windows events, propagate wait errors and honor existing deadline/cancellation contracts."
  - path: crates/runtime-c/tests/net.rs
    why: "Require p99, isolate files with Scratch, bound execution and retain measured suite output."
  - path: crates/runtime-c/tests/net_suite.c
    why: "Ready-socket cancellation, expired calls, stale wake/read reuse and interrupted POSIX waits."
  - path: docs/plans/phase-51-os-filesystem-process-library.md
    why: "Correct stale implementation-status prose for runtime fragments; no normative edit."
  - path: docs/status/phase-51.md
    why: "Align revision/status prose with rev 39 and link current validation."
  - path: AGENTS.md
    why: "Record the required gap re-verification and preserve its previous history."
  - path: docs/status/net-validation-follow-up.md
    why: "Record scope, evidence and limitations of this follow-up."
invariants_preserved:
  - "NetError remains closed; would-block is internal."
  - "Explicit authority, existing GC blocking bracket and partial write counts remain."
  - "No split sharing is enabled in N1; no resolver threads are added."
  - "Phase status remains Partial; no frozen rule or backend policy changes."
spec_gaps_found: []
tests_added:
  - "t_ready_cancel: ready accept/read/write, expired read/write/connect and unchanged queued data."
  - "t_read_after_wake: second read deadline after the first event wake; socket reuse afterward."
  - "t_interrupted_deadline: repeated Linux signals do not restart the original timeout."
  - "Existing accept/read signaled and polled latency assertions now check p99."
commands_run:
  - cmd: "cargo test -p runtime-c --test net --offline -- --nocapture (before fix)"
    result: fail
    note: "Expected regression failures; bounded harness exits instead of hanging."
  - cmd: "cargo test -p runtime-c --test net --offline -- --nocapture (final Windows)"
    result: pass
    note: "1 test, zero C suite failures, all p99 assertions pass."
  - cmd: "WSL clang suite_main.c net_fragment.c -O1 -Wall -Wno-unused-function -pthread; timeout 45 ./net_suite"
    result: pass
    note: "Actual current GC_RUNTIME plus the suite, separate net object; zero failures, all recorded p99 values within limits."
  - cmd: "WSL interrupted_main.c with net_fragment_mutant.c"
    result: pass
    note: "Negative control rejected as required: exit 1, interrupted 30 ms budget stretched to 285.3 ms."
  - cmd: "cargo test -p runtime-c --test net --test posix_backend --test os_process --offline -- --nocapture"
    result: pass
    note: "5 tests: net 1, process 2, POSIX/stub compilation 2."
  - cmd: "cargo test -p driver --test net --offline -- --nocapture"
    result: pass
    note: "2 tests: TypedNative TCP integration and plain program without network."
  - cmd: "cargo build -p driver -p codegen-c --offline"
    result: pass
    note: "Incremental-cache hard-link warning, copied files instead; no build error."
  - cmd: "cargo check --workspace --all-targets --offline"
    result: pass
    note: "exit 0"
  - cmd: "cargo clippy --workspace --all-targets --all-features --offline -- -D warnings"
    result: pass
    note: "exit 0; incremental-cache hard-link warnings use the copy fallback, no lint errors."
  - cmd: "cargo fmt --all -- --check"
    result: pass
    note: "exit 0"
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "1071 asserted, 74 documented check-only, 0 pending; banners/index/roadmap agree."
  - cmd: "tn build unspaced.tn --backend c"
    result: pass
    note: "Expected rejection E9003; compiler exit 1, not an LLVM or C network feature claim."
  - cmd: "python scripts/reverify_gaps.py --tn target/net-follow-up/tn.exe"
    result: pass
    note: "OPEN=3, DRIFT=0, REGRESSION=0, ok=219; no new closed-gap claim."
  - cmd: "python scripts/audit_consolidate.py"
    result: pass
    note: "61 phases, 762 gaps, 159 high, 194 root-cause mappings."
metrics_exceeded: []
open_risks:
  - "DNS/split are designs, not implementations; promote their public contracts before N4/N5 coding."
  - "Resolver error mapping/input limits still need the N5 normative increment."
  - "Winsock initialization race, setup allocation/handle failures, close-error propagation and whitespace fragment detection remain separate findings."
  - "GC-during-network-wait and split-specific race coverage remain future acceptance work."
  - "No full workspace test run or full language corpus run is claimed for this follow-up."
  - "Existing concurrent network changes remain uncommitted and are preserved."
```

Gap verification used frozen `target/net-follow-up/tn.exe`, SHA256
`407cebd5c00a5ee60f04092120b11889b4fd51353b5174717fd697f32fd6c26a`.
