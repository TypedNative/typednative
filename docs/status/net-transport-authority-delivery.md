# Transport, restricted authority and TLS contract — 2026-11-29

Transport and numeric network-authority restriction are implemented. TLS has its own adopted
specification and executable explicit-time feasibility evidence; **TLS is not implemented in
the standard library**. Resolver interruption and async/events remain deferred.

## Scope and contracts

- Phase51 rev44 reconciles listener setup with cancellable `connect`/`accept`.
- Phase51 rev45 §2.29–2.30 adopts and implements `Transport<E>`, immutable ancestor-intersected
  capabilities and final numeric endpoint checks. UDP keeps its send policy after authority drop.
- Phase50 rev114 (retained by rev115) protects explicit canonical/concrete destructor calls. Phase40 rev15–17 prevents
  weakening that protection through required/default/inherited slots and associated calls.
- Phase51 rev47 §2.32 adopts [TLS specification revision1](../plans/net-tls-specification.md).
  Concurrent filesystem rev46 §2.31 was preserved; TLS did not reuse its revision/section.

The owner retained application-supplied verification timestamps. The successful second native
TLS configuration uses a supported compile-time clock macro with a private per-thread scope,
not a mutable process-global clock switch and not flag clearing after path construction.
Eleven actual Windows handshakes exercise distinct timestamps, alternate intermediate selection,
real nested verification and two overlapping provider operations. Wrong name/trust/ALPN and
expired/future certificates reject. Raw EOF is distinct from close_notify. The first profile
explicitly rejects NUL ALPN IDs before C-string conversion and bounds timestamps through year3000.
These probes do not establish production crypto configuration, peer limits, Linux TLS or a
TypedNative adapter. Reports/scripts/configs/hashes are retained under
`target/net-next-contracts/tls-spike/{REPORT.md,CLOCK-REPORT.md}`.

## Evidence and concurrent changes

The acceptance compiler is `target/net-next-contracts/tn-delivery.exe`, SHA256
`f7bde1f6970709fc506c397fe91f95d6c212bfb7b3ee742609c0e4038242e21e`.
Its corpus is **2365 passed / 0 failed**. Ledger is **OPEN=5, DRIFT=0, REGRESSION=0, ok=224**.
The four new guard probes reject E4009; the prior move-parameter fix was concurrent work,
not a fix made by this delivery. Acceptance source manifest records 3861 inputs.

Windows focused public cases: **17/17**, including **7/7** new contract tests, both GC modes.
Native networking: **18/18**, including **7/7** policy cases (fault cleanup, refcount concurrency,
100000 ancestor layers, numeric/mapped/scoped addressing and wildcard algebra). Linux acceptance
public **17/17** plus native policy **7/7** pass on its matching cross-built compiler. Typechecker
unit tests **154/154**, trusted fixtures **84/84**, interface fixtures **52/52** pass.

The full nextest attempt ran **2660 tests: 2656 passed, 4 failed, 1 skipped**, exit100, 826.743s.
Do **not** describe this as a clean whole-workspace gate. Concurrent filesystem work changed
the runtime, standard-library text and fixtures during compilation/execution. The failures were:

| Test | Observed failure |
|---|---|
| driver::ui | New `OsError.BrokenPipe` fixture ran against a compiler without that arm. |
| driver::partial_moves_suite | The same `os_error_arms.tn` default-corpus failure. |
| driver::os_confinement | Link/confinement output disagreed with expectations during the filesystem transition. |
| runtime-c::posix_backend | Mock headers lacked the new filesystem fields/types/syscall declarations. |

The POSIX mock was extended with the declarations used by the current filesystem code, retaining
strict compiler warnings. A constant assertion in the concurrent links test was replaced with
equivalent platform branches: Windows keeps permission/cleanup assertions; POSIX still panics
if link creation fails. No assertion was weakened. Native replay `os_links` **1/1** and
`posix_backend` **2/2** pass. Current driver failure replays and latest compiler ledger/corpus
are recorded below when they finish; no clean single full-current-source run is implied.

A separate target avoids rewriting binaries while tests are running. Current compiler
`target/net-next-contracts/tn-latest.exe` SHA256
`89e4868bac8ab63b1d1dbf50243f44963aa7ee8b3a1229550bec99f15040c596` includes the concurrent
stdlib/runtime changes; its 16 relevant source hashes are in `latest-source-manifest.json`.
Initial HEAD was `1ab2f667`; concurrent commits moved it to `ad7e2d00`. No commit was created
by this delivery, and concurrent source/doc changes were preserved.

## ENG-6.1 record

```yaml
spec_ref: "Phase51 rev45/rev47 frozen; Phase50 rev115 frozen (rev114 guard retained); Phase40 rev17 frozen"
files_changed:
  - path: crates/resolve/src/std_net.tn
    why: "Transport conformance, shutdown state and checked authority entry points."
  - path: crates/resolve/src/std_net_authority.tn
    why: "Rule builders, immutable native snapshots, clone/drop and checked scalar bridge."
  - path: crates/resolve/src/std_net_udp.tn
    why: "Check bind/send rights and retain the complete send policy beyond authority lifetime."
  - path: crates/resolve/src/std_net_dns.tn
    why: "Check the independent resolve right in every form."
  - path: crates/resolve/src/stdlib.rs
    why: "Embed authority source and protect the canonical Drop slot; preserve concurrent filesystem edits."
  - path: crates/runtime-c/src/net_policy.c
    why: "Canonical numeric policy algebra with atomic native ownership and iterative cleanup."
  - path: crates/runtime-c/src/lib.rs
    why: "Embed native policy fragment and weak non-network stand-ins; preserve concurrent filesystem implementation."
  - path: crates/driver/src/native_tests.rs
    why: "Construct bootstrap authority with its zero/root policy field inside trusted dispatcher."
  - path: crates/ty/src/check/collect.rs
    why: "Recognized concrete destructors require trusted explicit invocation."
  - path: crates/ty/src/check/conformance.rs
    why: "All inherited/default contracts reject exposure of protected implementations/default candidates."
  - path: crates/ty/src/check/extension.rs
    why: "Enforce trusted access for associated functions."
  - path: crates/ty/src/check/type_member.rs
    why: "Enforce trusted access for receiverless generic-bound calls."
  - path: crates/driver/tests/net_contracts.rs
    why: "TCP/fake Transport, lifetime/policy and trust-boundary integration regressions."
  - path: crates/runtime-c/tests/net_policy.rs
    why: "Standalone native algebra/fault/concurrency/release tests with embedded source for cross-builds."
  - path: crates/driver/tests/net_adapters.rs
    why: "Distinct GC/no-GC scratch tags prevent parallel executable collisions."
  - path: crates/driver/tests/net_dns.rs
    why: "Update isolated conversion-guard harness for authority representation; production rights tested separately."
  - path: crates/runtime-c/tests/os_links.rs
    why: "Equivalent platform branches remove constant-assert lint in concurrent test."
  - path: crates/runtime-c/tests/os_files.rs
    why: "Format the concurrently added long assertion; no test behavior or expectation changed."
  - path: crates/runtime-c/tests/posix_backend.rs
    why: "Mock declarations keep compiling the concurrently extended POSIX provider, without changing provider behavior."
  - path: tests/trusted/explicit_drop.tn
    why: "Reject concrete/canonical/inherited explicit destructor calls."
  - path: tests/trusted/interface_trusted_conformance.tn
    why: "Reject required/default/shadowed-ancestor exposure."
  - path: tests/trusted/associated_trusted_access.tn
    why: "Reject concrete and generic associated-call bypasses."
  - path: tests/trusted/default_trusted_conformance.tn
    why: "Reject protected default exposure through another interface."
  - path: tests/interfaces/noncanonical_drop.tn
    why: "Keep ordinary user Drop semantics; matching expected sidecar added."
  - path: tests/interfaces/trusted_slot_safe_impl.tn
    why: "Allow safe concrete overrides of protected slots; matching expected sidecar added."
  - path: docs/ledger
    why: "Four deterministic trust/destructor probes plus registry/closed evidence."
  - path: docs/plans
    why: "CHANGELOG first, synchronized phase contracts and separate TLS specification."
  - path: docs/design
    why: "Record adopted contracts, author choices and provider/time evidence; retain external filesystem design."
  - path: docs/status
    why: "Record implementation scope and exact validation limitations."
  - path: docs/IMPLEMENTATION_PLAN.md
    why: "Synchronize owning phase revisions/status."
  - path: docs/superpowers/plans/2026-11-29-network-transport-authority.md
    why: "Track execution and rulings."
  - path: AGENTS.md
    why: "Record each ledger replay and final snapshot provenance."
invariants_preserved:
  - "Root authority remains unrestricted; every child is a conjunction with all ancestors."
  - "DNS grants lookup only; final numeric endpoint grants are checked at operation use."
  - "UDP bind/receive never grants arbitrary send rights; retained policy outlives authority."
  - "Wildcard/dual-stack/mapped/scope rules are explicit; restricted port-zero binds deny."
  - "Consuming close and automatic drop release exactly once; unsafe explicit teardown is protected."
  - "Generic Transport preserves its error domain and does not promise TLS retryability."
  - "TLS supplied time remains authoritative; no silent system-time or ALPN-NUL fallback."
  - "LLVM remains the development backend; C backend source was not extended."
spec_gaps_found:
  - description: "Phase50 Drop prose broadly forbade move receivers despite Phase24 and Transport consuming slots."
    marker: "Phase50 rev115 section4.3"
    resolution_chosen: "Normatively scope read self to Drop, retaining consuming static protocols and the unchanged interface-value ABI."
  - description: "Explicit Drop could release a borrowed authority while retaining automatic destruction."
    marker: "OWN-EXPLICIT-DROP / Phase50 rev114"
    resolution_chosen: "Protect canonical slot and recognized concrete destructors with E4009."
  - description: "Unprotected slots/defaults/associated calls could expose protected operations."
    marker: "TRUST-INTERFACE-EXPOSE, TRUST-DEFAULT-EXPOSE, TRUST-ASSOCIATED-CALL / Phase40 rev15–17"
    resolution_chosen: "Reject trust weakening across every contract/default candidate; check associated calls."
  - description: "Default selection differs across existing lookup paths."
    marker: "Phase40 rev17 / check_interface_trust"
    resolution_chosen: "Conservative trust compatibility across all candidate defaults; do not invent default-dispatch ordering or change MIR."
  - description: "A callback-only TLS timestamp cannot control parent selection before verification callbacks."
    marker: "TLS.6.1 / CLOCK-REPORT.md"
    resolution_chosen: "Supported compile-time clock hook with scoped per-thread timestamp; production implementation still outstanding."
  - description: "Candidate provider ALPN API truncates embedded NUL."
    marker: "TLS.3.3"
    resolution_chosen: "Explicit bounded non-NUL byte profile; reject before FFI, no UTF-8 restriction."
tests_added:
  - "7 driver contract tests, GC/no-GC and independent in-memory error type."
  - "7 native policy cases, including allocation failure and concurrent ownership."
  - "4 trusted compile-fail and 2 interface run-pass fixtures."
  - "4 deterministic ledger probes."
  - "Artifact-only TLS baseline and 11 caller-time handshakes with scoped/concurrent/nested verification."
commands_run:
  - cmd: "cargo fmt --all -- --check"
    result: pass
    note: "Acceptance and final current formatting pass; fmt-final-state.exit0 after formatting concurrent test assertions."
  - cmd: "cargo check --workspace --all-targets"
    result: pass
    note: "Acceptance and latest isolated target both passed."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: pass
    note: "Acceptance passed; latest passed after equivalent platform-branch test fix."
  - cmd: "cargo build --workspace; cargo test --workspace --doc"
    result: pass
    note: "Acceptance snapshot; includes frozen codegen-c build. Latest driver/codegen-c build also passed."
  - cmd: "cargo nextest run --workspace --no-fail-fast -j 8"
    result: fail
    note: "2656/2660 passed, 4 failures, 1 skipped, exit100, 826.743s; concurrent source/fixture transition and missing POSIX mock declarations. No clean full-run claim."
  - cmd: "tn-delivery.exe test tests"
    result: pass
    note: "2365 passed, 0 failed."
  - cmd: "python scripts/reverify_gaps.py --tn target/net-next-contracts/tn-delivery.exe"
    result: pass
    note: "OPEN5 DRIFT0 REGRESSION0 ok224; delivery ledger logs/exit0."
  - cmd: "Windows focused native/public and cross-built Linux conformance"
    result: pass
    note: "Windows native18/public17; Linux public17/policy7. Latest public and failure replays recorded below."
  - cmd: "python scripts/audit_consolidate.py"
    result: pass
    note: "phases61 gaps762 alta159 diag_rows81 status_blocks0 rc_mapped194."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "1074 asserted, 74 check-only, 0 pending; final replay required after final status updates."
metrics_exceeded:
  - rule_id: ENG-3.3
    value: "Up to six nested control/closure blocks in check_interface_trust (manual review)."
    justification: "One bounded ancestry/default-candidate walk owns the trust check; explicit overrides settle the target and protected defaults cannot leak. Avoid splitting solely for a metric or changing dispatch ordering."
open_risks:
  - "No clean single full-current-workspace run is claimed during concurrent filesystem edits."
  - "TLS provider/TypedNative/native integration, production resource/security review and Linux TLS remain unimplemented."
  - "Resolver active cancellation still occupies its worker until the system lookup returns."
  - "Async/event API still depends on the language executor."
  - "General default-dispatch ordering ambiguity is not resolved by the trust compatibility restriction."
```

## Final replay results

All final replays completed with exit0:

- Latest compiler networking **17/17** (`latest-network-replay.log/.exit`), with its 16 relevant
  source hashes unchanged through the run.
- Current failed-driver suites: confinement **2/2**, partial-move corpus **1/1**, UI **7/7**
  (`failure-replay.log/.exit`). Together with POSIX **2/2**, every failed full-run test passed replay.
- Current native links **1/1**, POSIX/mock **2/2** (`latest-fs-native.log/.exit`).
- Latest compiler corpus **2365 passed, 0 failed** (`corpus-latest.log/.exit`).
- Latest compiler ledger **OPEN=5, DRIFT=0, REGRESSION=0, ok=224** (`ledger-latest.log/.exit`).
- Latest isolated-target workspace check/clippy and driver/frozen-C build passed. The initial
  clippy failure in the concurrent links test was corrected without weakening its platform checks.
- Final formatter, status self-test/checker, revision comparison, local document links and
  `git diff --check` pass. Status output is `1074 asserted, 74 check-only, 0 pending`.

There was no second clean whole-workspace execution after the source/fixture transition. The
full attempt's four failures and replay scope remain part of this delivery, not silently discarded.
