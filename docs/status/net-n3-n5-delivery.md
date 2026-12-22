# std.net: TCP validation and N3–N5 delivery

Implemented and validated on Windows/Linux against Phase 51 rev43. Full workspace nextest: **2645/2645**, one pre-existing manual benchmark ignored; corpus **2358/0**. The overall phase remains Partial for its other deferred work.

```yaml
spec_ref: "Phase 51 rev 43, frozen sections 2.24–2.28; phase remains Partial"
files_changed:
  - path: "crates/driver/tests/net_adapters.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/driver/tests/net_dns.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/driver/tests/net_split.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/driver/tests/net_udp.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/resolve/src/std_net_dns.tn"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/resolve/src/std_net_split.tn"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/resolve/src/std_net_udp.tn"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/src/net_dns.c"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/src/net_split.c"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/src/net_udp.c"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net_dns.c"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net_dns.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net_split.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net_split_suite.c"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net_udp.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net_udp_suite.c"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "docs/status/net-n3-n5-delivery.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "docs/superpowers/plans/2026-11-29-network-n3-n5.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "tests/trusted/net_raw_wait_helpers.tn"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "AGENTS.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "crates/driver/tests/net.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/resolve/src/std_net.tn"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/resolve/src/stdlib.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/src/lib.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/src/net.c"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net_failures.rs"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net_faults.c"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "crates/runtime-c/tests/net_suite.c"
    why: "Network bridge, integration and ownership/timeout regressions"
  - path: "docs/IMPLEMENTATION_PLAN.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "docs/design/net-provider-design.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "docs/plans/CHANGELOG.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "docs/plans/README.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "docs/plans/phase-51-os-filesystem-process-library.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "docs/status/phase-51.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "manual/09-stdlib.md"
    why: "Synchronize contracts, status, documentation and verification evidence"
  - path: "scripts/linux-probe.ps1"
    why: "Synchronize contracts, status, documentation and verification evidence"
invariants_preserved:
  - "LLVM-only feature development; codegen-c still builds; E9003 remains the frozen-C guard."
  - "The real net fragment links only for tokenized program references; context-only code still links through weak stand-ins."
  - "No external dependency, event loop, duplicate socket or split helper thread."
  - "Socket owners/halves are transferable and not shareable; borrows prevent close during same-direction use."
  - "Absolute budget and token checked before attempts and between write blocks; accepted bytes remain observable."
  - "DNS admits at most four active workers and sixteen queued jobs; abandoned active lookups retain their worker."
  - "Workers retain only native input/result state; queued/active/done ownership determines exact cleanup."
  - "Explicit close reports native errors and consumes ownership; Drop ignores errors."
spec_gaps_found:
  - description: "The initially proposed aggregate/tuple split result cannot transfer each half using default language settings."
    marker: null
    resolution_chosen: "Resolved before final implementation by CHANGELOG and Phase 51 rev42/rev43: single-extraction TcpSplit carrier; no compiler feature or experimental flag. No unresolved code marker remains."
tests_added:
  - "TCP atomic non-inheritance at creation/accept, real GC during blocked read, reset/EOF/invalid accept, setup rollback and exact close."
  - "Deterministic EINTR in connect/accept/read/write with original deadline, cancellation and accepted-prefix oracles."
  - "UDP empty/truncated packets, consumed truncation, endpoints, exclusive binding, families, dual-stack/v6-only and Windows ICMP reset suppression."
  - "Split 8 MiB simultaneous traffic per direction, independent cancellation, both release orders, one FIN/one final close, event-creation/mask rollback and forced lost-wake interleaving."
  - "Public GC/no-GC carrier extraction/drop, graceful success/timeout/cancellation and alloc.io read_to_end/BufReader/copy_to with byte-for-byte oracles."
  - "DNS fake-resolver saturation, queued/admission/active cancellation, capacity races/recovery, late cleanup, initialization rollback, process exit and system localhost/numeric resolution."
  - "Actual event/pipe DNS cancellation latency at p99; raw token helpers rejected with E4009."
commands_run:
  - cmd: "cargo build --workspace --offline"
    result: pass
    note: "workspace-build-final.log/.exit=0; includes frozen codegen-c. Initial parallel attempt hit a running tn.exe file lock; isolated replay succeeded."
  - cmd: "cargo fmt --all -- --check"
    result: pass
    note: "final-fmt.exit=0"
  - cmd: "cargo check --workspace --all-targets --offline"
    result: pass
    note: "final-check.exit=0"
  - cmd: "cargo clippy --workspace --all-targets --all-features --offline -- -D warnings"
    result: pass
    note: "final-clippy.exit=0; environment incremental hard-link fallback warnings preserved."
  - cmd: "cargo nextest run --workspace --no-fail-fast --test-threads 8 --offline"
    result: pass
    note: "nextest.log/.exit=0: 2645 tests across172 binaries, 2645 passed, 1 skipped (existing manual completion latency measurement); 674.210s. TN_TEST_TN points at frozen tn-final.exe."
  - cmd: "cargo test --workspace --doc --offline"
    result: pass
    note: "doctests.log/.exit=0; complements nextest, which excludes doctests."
  - cmd: "target/net-n3-n5/tn-final.exe test tests"
    result: pass
    note: "corpus.log/.exit=0: 2358 passed, 0 failed."
  - cmd: "python scripts/reverify_gaps.py --tn target/net-n3-n5/tn-final.exe"
    result: pass
    note: "ledger.log/.exit=0: OPEN=3, DRIFT=0, REGRESSION=0, ok=219. AGENTS Last run updated."
  - cmd: "python scripts/audit_consolidate.py"
    result: pass
    note: "audit.log/.exit=0: phases61/gaps762/alta159/rc_mapped194."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "status-self/status.exit=0; 1071 asserted, 74 documented check-only, 0 pending. Banners/index/roadmap agree."
  - cmd: "cargo zigbuild targeted runtime-c and driver network suites; WSL tn-linux replay"
    result: pass
    note: "target/net-n3-n5/linux/delivery.yaml records exact commands, immutable artifacts and hashes: ten suites, runtime11 + public10 =21 passed, zero failed/ignored. Includes UDP/split/DNS/adapters GC/no-GC."
  - cmd: "Windows targeted native and public network suites; EINTR interposition and negative controls"
    result: pass
    note: "All21 current tests also pass in full nextest. Earlier native evidence: target/tcp-inheritance[/eintr], net-n3-native, net-n4-native, net-n5. See resolved validation issues below."
  - cmd: "Changed Markdown local-link check; git diff --check"
    result: pass
    note: "doc-links.log/.exit=0 (11 links); diff.log/.exit=0. Source hashes in final-inputs.json remain unchanged after gates."
metrics_exceeded:
  - rule_id: "ENG-3.1/ENG-3.4"
    value: "Native UDP operation dispatch, staged DNS pool setup/settlement and Windows AcceptEx settlement exceed the suggested branch/length targets."
    justification: "Keep coherent OS-resource rollback and synchronized state transitions together; platform helpers and separate UDP/split/DNS source files bound responsibilities without a speculative generic engine."
open_risks:
  - "A stalled getaddrinfo cannot be forcibly stopped; its bounded worker remains occupied until it returns or the process exits."
  - "Cancellation latency is a host measurement at p99, not a hard scheduling maximum."
  - "Transport/TLS, numeric authority attenuation, HTTP, async and additional socket-option families remain deferred."
  - "The language still has no general std.thread spawn API: simultaneous split pressure is tested with native worker threads; public wrappers/type properties/adapters are validated separately."
```

Historical failing-before and native negative controls:

- `target/tcp-inheritance/delivery.yaml` and `target/tcp-inheritance/eintr/delivery.yaml`.
- `target/net-n3/red.log`, `target/net-n3-native/` and integrated UDP parallel-scratch failure/replay.
- `target/net-n4/red-properties.log`, `target/net-n4-native/delivery.yaml` (19 controls).
- `target/net-n5/delivery.yaml` and `initial-delivery.yaml` (notifier, queue-limit and missing-close controls).
- `target/net-n3-n5/raw-helper-red.log` (old code accepted fabricated token), `raw-helper-green.log` (E4009).

Final compiler and source snapshot: `target/net-n3-n5/tn-final.exe` SHA256 `3456cf9f469145da2bed7cdda7ce8f0f8a97d71c6fd85460a0a62648cfb50135`; source hashes in `final-inputs.json`.

No commit or push requested for this increment.

DNS latency instrumentation records API return before joining the test thread; join latency is retained separately as diagnostic output. This corrects an earlier join-inclusive timing failure without weakening the API p99 <2 ms target. See `target/net-n5/resume-delivery.yaml`.

Resolved validation issues (the original failing logs are retained):

- New UDP native tests initially shared one Scratch tag. A normal parallel cargo test failed; tags now include each case. The normal seven-case parallel replay and full nextest pass.
- A concurrent Windows build attempted to replace a running tn.exe. Tests use an immutable compiler snapshot; the isolated final workspace build exits0. No assertion was weakened.
- Raw-token helper calls previously compiled from ordinary code. The six E4009 call sites now pass the compile-fail corpus, and public API/adapters still pass.
- TCP EINTR handling has failing-before Windows/Linux tests and fifteen deterministic scenarios per platform preserving deadlines, cancellation and accepted prefixes.
- DNS initially waited only on sliced CV polling. The actual-token regression rejects that code; event/pipe notices now pass API p99 <2 ms. Pool-limit and missing-close mutants are rejected. Native Linux ASan/UBSan evidence is recorded in target/net-n5/delivery.yaml.

Final Linux compiler SHA256: `0851cafe56d5549cd218f390808a4c6b1b1cc2b1af31abd5393f2576e532565c`.
Windows current-source TCP signaled p99: accept0.147ms/read0.157ms; polled p99: accept32.017ms/read32.079ms (`target/tcp-inheritance/eintr/windows-final.log`). DNS signaled p99 active/queued/admission: Windows0.194/0.191/0.161ms (integrated native log), Linux0.039/0.066/0.086ms (final Linux summary). Host scheduling outliers are not a real-time guarantee.
