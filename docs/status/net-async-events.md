# std.net async/events — implementation and acceptance

Date: 2026-12-04. Contract: [approved design rev1](../design/net-async-events-design.md), Phase47 rev84 §15.3 and Phase51 rev61 §2.40 (async contract adopted at rev55). Implementation and acceptance are complete for the approved contract. The complete prepared-provider Windows gate and the scoped Linux validation pass; earlier failed/interrupted attempts remain recorded below.

## Behavior

The additive TCP, UDP, split, readiness, graceful-close and DNS `*_async` APIs return cold canonical Tasks. Await/spawn executes them; pending native operations park their awaiting parents while siblings continue. The idle executor waits on OS notifications. Application tasks, probes and destructors remain on the executor thread. Windows wait callbacks only signal the retained driver event; disposal disarms and drains them. Linux uses poll with per-operation error isolation. Native registrations retain socket/state ownership and never retain managed byte-buffer pointers.

DNS preserves the original four workers and sixteen queued requests. Waiting Tasks use capacity/completion notices and own copied names. Canceling an active Task abandons its result; it does not cancel the underlying system lookup.

`AsyncTransport<E>` has three Task slots. `AsyncTlsStream<T,E>` and blocking `TlsStream<T,E>` share one TLS protocol pump through async/ready adapters. Configuration still supplies explicit roots and application verification time before chain selection. Started pending TLS operations leave the stream terminal when abandoned, including suspension in the underlying transport shutdown. Cold construction remains inert; owning inputs are disposed normally if their Task is dropped.

The compiler now distinguishes a function's immediate program-storage effects from execution effects of its returned Task, keyed by concrete BodyKey. Parameters/captures retain those effects through ordinary and closure factories. Spawned effects remain reserved through their owning scope's join; direct drive checks the driven Task. Existing local ownership, capture, unknown-target and no-GC retention guards remain. Pretty printing preserves direct `spawn task_call();` versus an explicit block that merely constructs/drops a Task.

Programs importing only `std.context` retain weak native fallbacks. Async fallbacks return real cold Tasks that settle as Unsupported; real network definitions replace them. LLVM is the development backend; frozen C still builds and rejects network use under the existing policy.

## Source and tools

Implementation baseline: committed d2f98529. Current acceptance parent: **9cb2d7d08902809b034dbf857d835fa576625eb6**, including the independently committed literal-bound correction and filesystem rev56–61. The final copy `target/net-async/acceptance-latest` overlays only the82-path task whitelist; `latest-inputs.json` records its inputs and `latest-base.txt` its parent. Foreign uncommitted Unix permissions (including overlapping stdlib/runtime files), analysis/members, its test and `docs/status/phase-51.md` evidence are preserved and excluded. The two shared Rust files apply only the net patch onto the committed parent; `latest-merge-review.json` confirms the committed filesystem API remains and foreign Unix permissions are absent.

Windows compiler `tn-latest.exe` SHA256: **180c7014ae9376c128d7587e377cd0d4fc86b409cd77b93a4daec2027164da56**. Windows build/check/clippy/fmt/doctests pass on this source. Current ledger/audit pass: **OPEN5, DRIFT0, REGRESSION0, ok249**, recorded in AGENTS (`ledger-latest-retry.log/.exit`, `audit-latest-retry.log/.exit`). The new probes cover captured-spawn loans, cold ordinary factories and closure-forwarded Task storage effects; their baseline/corrected outcomes are retained.

Windows TEMP/TMP/TMPDIR, Scratch and build/native caches are under TypedNative; Scratch uses native backslashes. No global security, temp or WSL settings were changed. TLS uses the pinned offline provider, Strawberry Perl and JOM already installed under target/tls-build-tools. Actual nextest-context four-mode preparation passes (`latest-provider-prepare-retry.log/.exit`,324.507s); each original compiler/application bound is retained. The complete run uses8 test processes and4 workers per corpus sweep. Six prepared provider bundles/2076 archive/header/marker files were recorded before the remaining TLS cases (`current-provider-prepared.json`).

Linux explicitly uses WSL `tn-linux`, ext4 scratch under /root/tn-net-async, and the existing /root/tn-tls/provider_env.sh for the pinned provider/full Perl modules. Sources are cross-built from the same acceptance copy. No full Linux Rust-workspace gate is claimed; the requested network/TLS/async suites, corpus and optimization/GC matrices are the Linux scope.

## Acceptance results

| Check | Current result | Evidence under target/net-async |
| --- | --- | --- |
| Windows workspace build/check/clippy/fmt/doctests | Pass | latest-build/check/clippy/fmt/doctests.log/.exit |
| Windows complete nextest, prepared provider | Pass: Summary [1288.446s] 2903 tests run: 2903 passed (34 slow), 1 skipped | latest-nextest-full.log/.exit |
| Windows public network O0/O2 × GC/noGC | 20/20 exact outputs | latest-windows-public.json/.log/.exit |
| Windows corpus | 2469 passed,0 failed | latest-corpus.log/.exit |
| Linux public network O0/O2 × GC/noGC | 20/20 exact outputs | latest-linux-public.log/.exit |
| Linux corpus | 2469 passed,0 failed | latest-linux-public.log/.exit |
| Linux24 relevant native/driver/provider binaries | 24/24 pass; TLS async9/9, async43/43, public TLS21/21 | latest-linux-retry.log/.exit; latest-linux-artifacts.json |
| Ledger and audit, current parent | OPEN5/DRIFT0/REGRESSION0/ok249; exit0 | ledger-latest-retry.log/.exit; audit-latest-retry.log/.exit |
| Independent current-parent storage checks | 52/52 expected analysis outcomes on ef6;19 compiler/test inputs unchanged | current-review.md; review/current/matrix.json; latest-merge-review.json |
| ECS20 reachable LLVM comparisons | 20/20 identical on final compiler | benchmark-latest-ir.log; benchmark/ |
| Paired ECS runtime measurements | 20 exact-output cases; median after/before ratios 0.955–1.053 | benchmark-latest-control.log/.exit; benchmark/triplet-results.json |
| Status self-test/check after final prose | Pass | latest-status*.log/.exit |

Native event tests explicitly check result size16, alignment8 and code offset8,96 parked waiters, callback draining, GC roots held only by parked frames, no-GC balance, cancellation/deadline precedence, error capture and harvest fairness. Socket tests check96 real sockets and an idle120ms deadline with fewer than40 probes. DNS tests cover bounded admission, queued/active abandonment, late/untaken outputs and native allocation failures. TLS fixtures cover custom transports, short I/O, distinct interleaved verification times, borrowed stream/buffer loans, owned errors and started-operation abandonment in O0/O2 with/without GC.

Earlier dedicated worker results (net-notes/dns-notes/tls-notes) and the initial focused compiler results are supporting history; they do not replace the current-source acceptance. Final-gate compiler suites: analyses397/397, async43/43, pretty29/29 and formatter7/7. Independent review reproduced the material defects before fixes, then independently replayed52 analysis checks against the ef6 acceptance compiler and19 owned source files; those19 compiler/test files remain unchanged in the final snapshot. It found no remaining actionable issue in that review scope. Native mixed sync/async Windows subscriptions pass O0/O2 with30 unsplit and30 split transitions each; weak fallback/strong replacement lifecycle review passes8 native executions.

Timing interpretation: the first five paired samples ranged0.909–1.084; a fresh15-pair replay ranged0.955–1.105, with the slower cases changing between runs. Individual work sections are commonly2–4ms. A fresh51-triplet randomized replay added an identical-before A/A control: control median ratios0.939–1.035, after/before median ratios0.955–1.053, per-pair median ratios0.979–1.040. Original executables, workloads and output assertions were unchanged. All20 reachable LLVM comparisons and every output/checksum match. This evidence shows timing dispersion rather than a reproducible lowering regression; it is not a precise microbenchmark of event throughput. Raw five/15-pair and51-triplet results are retained in benchmark/ and benchmark-latest-timing-five/15 and benchmark-latest-control logs.

The `tn test tests` corpus sweeps are check-only; executable output assertions are exercised by the full Windows sidecar/UI suites and the dedicated Linux matrices. Linux validation uses WSL2/ext4 and the Zig cross toolchain; no full Linux Rust-workspace or macOS acceptance is claimed. Prepared provider files2076/2076 retained their hashes and timestamps (`latest-provider-unchanged.json`).

## Intermediate failures and corrections

All original logs remain; no thresholds or assertions were weakened.

- Missing leaf/socket/DNS/TLS APIs were observed before implementation. Native include placement and late _GNU_SOURCE initially broke emitted fragments; feature macros now precede system headers.
- Initial captured spawn produced false E1101/E1102. Removing all capture loans was rejected because an existing exclusivity control failed; the final change removes only the redundant Task read loan. Later reviews exposed lost global exclusions, closure-return parameter provenance and cold factory effects; canonical immediate/returned-Task summaries and scope tracking close those cases. New probes retain the original committed-baseline defects.
- Formatter inserted braces around direct spawn, changing output1 to empty output. The eight original/formatted O0/O2 GC/noGC executions now preserve output1.
- Started TLS read abandonment originally allowed reuse; a second review reproduced the same gap specifically in underlying shutdown. Poisoning spans both waits. Before/after true/false versus true/true and four-mode independent direct-link controls are retained.
- TLS harness scratch collisions and duplicate allocation-counter declarations were corrected without changing their assertions. Native Linux O2 assertions explicitly remain enabled despite the clang shim's release profile.
- Cross-built socket harness tried to open Windows source paths on Linux. Embedded identical sources replace those runtime path reads. Invalid native FD handling originally failed an unrelated parked Task; the deterministic native regression now isolates the error.
- A one-second native refused-connect test bound was invalid on Windows. The before-product control passes with the established five-second native test bound; speculative product edits were reverted. Application/public deadlines were unchanged.
- Sandbox provider preparation failed at build_libs; prepared tools work outside the sandbox. CLI-only warmup did not prepare every actual nextest environment: concurrent JOM builds caused original180s compiler-command timeouts. Four-mode preparation now executes inside nextest before the full run.
- The configured forward-slash Scratch path made cmd mklink reject Users as an option. The exact native-backslash control passes. Correcting only per-run Scratch/TEMP paths restores the three original junction/link tests3/3.
- A global TN_INCR_DIR override distorted three workspace target-location assertions. Removing that validation-only override restores all six original workspace tests6/6 and keeps default test caches inside their repository-local Scratch directories.
- An inconsistent source capture during independent numeric-bound edits produced E0061. Those working changes were preserved and excluded until ef6ba926 committed them; final acceptance includes that coherent commit.
- Under overlapping Linux load, an initial90s public command timed out before producing an executable; isolated check passes6.025s, unchanged-limit replay passes20/20. An earlier parallel TLS source check exceeded its original30s bound; current replay preserves that bound, with async TLS serialized. Failed attempts remain separate from any final success claim.
- Latest non-Windows/non-Linux portability compilation exposed an unused `block` parameter in `tn_async_io_harvest`. An explicit void cast fixes it: original fallback tests fail2/2 without the cast and pass2/2 after a fresh rebuild. An initial green attempt reused the older red object after restoring an old file timestamp; the forced fresh rebuild is the valid green evidence.
- Previous overlapping Linux native runs exceeded the original latency bounds while functional counters remained correct. Three idle repetitions of each exact failing DNS/TCP binary pass with original assertions and bounds (`linux-idle-replays.log/.exit`). The newest-source24-binary replay also passes with the original assertions and bounds.
- Latest sandbox ledger attempt hit WinError5 before valid counts, and WSL hit E_ACCESSDENIED. Both failed attempts are retained. Ledger outside sandbox passed and was recorded; WSL validation outside that restriction passes without changing its configuration.
- Manual execution of a hyphenated ledger filename produced E4312; the identical valid-module copy reproduces the baseline/corrected outcomes. The actual ledger runner uses probe.tn.

## Boundaries

This contract adds no async filesystem/process API, public future/executor/callback framework or additional I/O interface hierarchy. True cancellation of an active system DNS call, Unix/multicast/raw/socket passing, mTLS/system roots/revocation/session resumption remain future work. HTTP/HTTPS belongs above the transport layer.

## ENG-6.1 delivery record (final gate pending)

```yaml
spec_ref: "Phase47 rev84 / Phase51 rev61 (async adoption rev55), frozen; approved net-async-events design rev1"
files_changed:
  - path: "AGENTS.md"
    why: "Record deterministic gap probes and every ledger run."
  - path: "crates/analyses/src/alias.rs"
    why: "Preserve capture loans and immediate/returned-Task storage effects through execution and joins."
  - path: "crates/analyses/src/mir_access.rs"
    why: "Preserve capture loans and immediate/returned-Task storage effects through execution and joins."
  - path: "crates/analyses/src/mir_access/deferred_storage.rs"
    why: "Preserve capture loans and immediate/returned-Task storage effects through execution and joins."
  - path: "crates/codegen-llvm/src/runtime.rs"
    why: "Select and concatenate the LLVM event runtime and network fragments."
  - path: "crates/driver/tests/async_await.rs"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/fmt.rs"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/net_dns_async.rs"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_async.rs"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_abandon.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_buffer_loan.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_clocks.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_loopback.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_memory.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_shutdown_abandon.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_shutdown_step.c"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_step.c"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_stream_loan.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/driver/tests/tls_fixtures/async_surface.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/mir/src/async_lower.rs"
    why: "Preserve capture loans and immediate/returned-Task storage effects through execution and joins."
  - path: "crates/mir/src/lower.rs"
    why: "Preserve capture loans and immediate/returned-Task storage effects through execution and joins."
  - path: "crates/pretty/src/lib.rs"
    why: "Preserve direct-spawn semantics in formatted source."
  - path: "crates/pretty/src/stmt.rs"
    why: "Preserve direct-spawn semantics in formatted source."
  - path: "crates/resolve/src/std_net_async.tn"
    why: "Expose cold Task networking and register its standard-library sources."
  - path: "crates/resolve/src/std_net_async_core.tn"
    why: "Expose cold Task networking and register its standard-library sources."
  - path: "crates/resolve/src/std_net_dns_async.tn"
    why: "Expose cold Task networking and register its standard-library sources."
  - path: "crates/resolve/src/std_net_tls.tn"
    why: "Share the TLS pump across blocking and async transports; preserve clocks and terminal state."
  - path: "crates/resolve/src/std_net_tls_async.tn"
    why: "Share the TLS pump across blocking and async transports; preserve clocks and terminal state."
  - path: "crates/resolve/src/stdlib.rs"
    why: "Expose cold Task networking and register its standard-library sources."
  - path: "crates/runtime-c/src/async_io.c"
    why: "Park native leaves and propagate wakes with frame roots and disposal safety."
  - path: "crates/runtime-c/src/async_io.h"
    why: "Park native leaves and propagate wakes with frame roots and disposal safety."
  - path: "crates/runtime-c/src/async_runtime.c"
    why: "Park native leaves and propagate wakes with frame roots and disposal safety."
  - path: "crates/runtime-c/src/lib.rs"
    why: "Select and concatenate the LLVM event runtime and network fragments."
  - path: "crates/runtime-c/src/net.c"
    why: "Nonblocking socket progress, bounded DNS notices or canonical weak fallbacks."
  - path: "crates/runtime-c/src/net_async.c"
    why: "Nonblocking socket progress, bounded DNS notices or canonical weak fallbacks."
  - path: "crates/runtime-c/src/net_async_stubs.c"
    why: "Nonblocking socket progress, bounded DNS notices or canonical weak fallbacks."
  - path: "crates/runtime-c/src/net_dns.c"
    why: "Nonblocking socket progress, bounded DNS notices or canonical weak fallbacks."
  - path: "crates/runtime-c/tests/async_events.c"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/runtime-c/tests/async_events.rs"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/runtime-c/tests/async_runtime.c"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/runtime-c/tests/net_async.c"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/runtime-c/tests/net_async.rs"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/runtime-c/tests/net_dns_async.c"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/runtime-c/tests/net_dns_async.rs"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "crates/runtime-c/tests/net_dns_async_core.c"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "docs/IMPLEMENTATION_PLAN.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "docs/design/README.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "docs/design/net-async-events-design.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "docs/ledger/closed.tsv"
    why: "Record deterministic gap probes and every ledger run."
  - path: "docs/ledger/probes.tsv"
    why: "Record deterministic gap probes and every ledger run."
  - path: "docs/ledger/probes/ASYNC-CAPTURED-SPAWN-BORROW.tn"
    why: "Record deterministic gap probes and every ledger run."
  - path: "docs/ledger/probes/ASYNC-COLD-FACTORY-STORAGE.tn"
    why: "Record deterministic gap probes and every ledger run."
  - path: "docs/ledger/probes/ASYNC-TASK-CLOSURE-STORAGE.tn"
    why: "Record deterministic gap probes and every ledger run."
  - path: "docs/plans/CHANGELOG.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "docs/plans/README.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "docs/plans/net-async-implementation-plan.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "docs/plans/phase-47-async-parallel.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "docs/plans/phase-51-os-filesystem-process-library.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "docs/status/net-async-events.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "manual/09-stdlib.md"
    why: "Document the approved contract, implementation status, usage and acceptance evidence."
  - path: "tests/net_async/buffer_loan_conflict.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/captured_siblings.expected"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/captured_siblings.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/parallel_suspend.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/settlement.expected"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/settlement.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/split_duplex.expected"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/split_duplex.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/tcp_siblings.expected"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/tcp_siblings.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/udp_zero.expected"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/net_async/udp_zero.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_spawn_forms.expected"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_spawn_forms.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_spawn_storage_conflict.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_spawn_storage_join.expected"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_spawn_storage_join.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_storage_closure_forward.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_storage_cold_factory.expected"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_storage_cold_factory.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_storage_factory_drive.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
  - path: "tests/parallel/async_storage_factory_immediate_write.tn"
    why: "Exercise API behavior, ownership, cleanup, effects and formatting with deterministic controls."
invariants_preserved: [cold_Task_construction, executor_thread_application_execution, source_buffer_token_loans, conservative_unknown_task_effects, captured_native_errors, bounded_DNS_pool, explicit_authority, application_TLS_verification_time, frozen_C_backend]
spec_gaps_found: []
tests_added: [native_event_lifecycle, native_socket_progress, bounded_async_DNS, public_network_matrices, generic_async_TLS, capture_and_storage_exclusions, spawn_formatter_execution, three_deterministic_ledger_probes]
commands_run:
  - cmd: "workspace build/check/clippy/fmt/doctests"
    result: pass
    note: "Current coherent parent9cb2d7d0 plus the scoped implementation."
  - cmd: "complete nextest with prepared provider; selected Linux suites; benchmark replay"
    result: pass
    note: "Final acceptance passed on committed9cb2d7d0 plus the explicit own-path whitelist; no full Linux Rust-workspace gate claim."
  - cmd: "python scripts/reverify_gaps.py --tn ../tn-latest.exe; python scripts/audit_consolidate.py"
    result: pass
    note: "OPEN5 DRIFT0 REGRESSION0 ok249; each run recorded in AGENTS."
metrics_exceeded:
  - rule_id: ENG-3.4
    value: "Task-storage body transfer about160 executable lines; scope checker about110 lines, over advisory80-line target."
    justification: "One canonical owner keeps immediate/result substitution and structured scope effects together; focused tests and independent review cover all transfer forms."
open_risks: []
```
