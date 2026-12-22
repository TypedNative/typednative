# std.net Linux validation and portable DNS conformance inputs

The cross-built runtime DNS test now carries its three C inputs and writes them under its owned scratch directory. Relative includes and test-only syscall interposition keep the same ordering. This lets the Linux executable run without access to the Windows build checkout.

The original binary passes `C:\Users\...\crates\runtime-c/tests/net_dns.c` to the Linux Zig clang shim. That file cannot be opened there, producing `CacheCheckFailed` before any DNS test mode executes. The unchanged C fixture passes all five original modes once materialized on Linux. No resolver implementation, cache policy, limits, deadlines or public API changed.

```yaml
spec_ref: "Phase51 section2.28 rev40 and section2.32 rev47; Phase20 rev12; Phase54 rev18; frozen"
files_changed:
  - path: crates/runtime-c/tests/net_dns.rs
    why: Embed and materialize the C fixture, socket core and resolver source in Scratch, replacing the Windows-only runtime source path.
  - path: docs/status/net-linux-validation.md
    why: Record Linux acceptance and the red/green reproduction.
  - path: docs/status/codec-no-gc-retention.md
    why: Link the later Linux validation while preserving the historical Windows-only acceptance scope.
  - path: docs/status/phase-51.md
    why: Record the fresh network validation without changing the phase classification.
  - path: AGENTS.md
    why: Record baseline and final ledger verification.
invariants_preserved:
  - All original DNS latency, pool, initialization, shutdown and real-system modes remain enabled.
  - Strict C warning flags and existing timeout/latency assertions are unchanged.
  - C source bytes and macro interposition ordering are unchanged.
  - Scratch owns and removes every materialized input and native executable.
  - No compiler, production runtime, stdlib, public API or normative specification changes.
  - TLS uses the original explicit application verification time and deadlines.
spec_gaps_found: []
tests_added:
  - Existing runtime-c/net_dns integration test now runs cross-host without build-host source files; its original binary fails and corrected binary passes under the same Linux compiler.
commands_run:
  - cmd: cargo zigbuild -p runtime-c --test net_dns --target x86_64-unknown-linux-gnu
    result: pass
    note: Original Windows-built binary fails on Linux with CacheCheckFailed; corrected binary passes1/1 and all five original modes in2.19s.
  - cmd: cargo test -p runtime-c --test net_dns -- --nocapture
    result: pass
    note: Windows1/1,13.94s,all five modes.
  - cmd: Linux runtime-c network and TLS suites, serial
    result: pass
    note: Native22/22 across net/net_failures/net_udp/net_split/net_dns/net_policy/tls/tls_configs/tls_metrics; all exit0.
  - cmd: Linux driver net/net_udp/net_split/net_dns/net_adapters/net_contracts/tls
    result: pass
    note: Public38/38,including TLS21/21 in768.23s,using the original GC/no-GC cases and matching frozen Linux compiler.
  - cmd: Linux tn test tests
    result: pass
    note: 2406 passed,0 failed.
  - cmd: Linux original codec fixtures at O0/O2 GC/no-GC
    result: pass
    note: Four original fixtures,16 native runs with exact output checks; owning-input no-GC cases retain assert_no_leak. The first shell comparison retained CRLF from expected files; all16 were repeated with the Rust oracle CRLF-to-LF normalization and explicit raw exit codes.
  - cmd: Linux link/tls_provider
    result: pass
    note: Provider isolation/cache/activation1/1,52.20s.
  - cmd: cargo build --workspace
    result: pass
    note: Includes frozen codegen-c.
  - cmd: cargo check --workspace --all-targets
    result: pass
  - cmd: cargo clippy --workspace --all-targets --all-features -- -D warnings
    result: pass
  - cmd: cargo test --workspace --doc
    result: pass
  - cmd: cargo fmt --all -- --check
    result: pass
  - cmd: python scripts/reverify_gaps.py --strict --tn tn-final.exe
    result: pass
    note: Baseline and final Windows ledger both exit0,OPEN5/DRIFT0/REGRESSION0/ok244.
  - cmd: python scripts/audit_consolidate.py
    result: pass
  - cmd: python scripts/check_status.py --self-test; python scripts/check_status.py
    result: pass
    note: All banners,index and roadmap classifications agree.
metrics_exceeded: []
open_risks:
  - This is the complete selected std.net/TLS validation, not a full Rust-workspace Linux gate.
  - Ledger verification uses the frozen Windows compiler; Linux has no Python interpreter available in the test environment and no Python dependency was installed for this test-only correction.
```

Acceptance source is committed `c915805b` plus only the DNS test-harness correction, isolated under `target/net-linux/source` and copied to `/root/tn-net-linux-c915/source` on WSL2 ext4. Concurrent filesystem/AsPath and BOUND-INT-LITERAL-UNCHECKED edits are excluded and preserved. The 7638-file source manifest SHA256 is `aae14709c442c6e967f8c62e9544776a2695e80228b24f98c2eece5c38acfdba`.

Linux host: WSL2 kernel6.18.58.1-microsoft-standard-WSL2 x86_64. Native compiler is the existing Zig0.14.1 clang19.1.7 shim. TLS uses the previously prepared pinned OpenSSL3.5.9 provider and Perl environment; no system trust roots or wall-clock substitution. Rust binaries are cross-built on Windows with cargo-zigbuild and CARGO_INCREMENTAL=0, then copied to ext4. The matching compiler is selected through TN_TEST_TN. Every native suite runs serially with its original deadlines.

The five DNS modes cover p99 active/queued/admission cancellation latency, 4 workers/16 queued requests, backpressure without replacement workers, validation/error mapping/all results, abandoned completion and cleanup races, initialization rollback/retry, process shutdown with blocked workers and queued callers, and real localhost/IPv4/IPv6/numeric-port results. The focused Linux green run measured signaled p99 active0.041ms, queued0.067ms and admission0.048ms. Thresholds were not changed.

ENG-4.4: no assertion or test mode was removed or relaxed. C fixtures are incorporated byte-for-byte from the same snapshot and materialized with their original relative layout. The test function grows from67 to78 physical lines, within the ENG-3.4 review range. ENG-5.2 is not triggered because lowering, MIR, backend and production runtime are unchanged. Validation is scoped to the test harness and std.net/TLS; the preceding c915805b Windows full-workspace2708/2708 result remains historical evidence, not a rerun of this patch.

Evidence: `target/net-linux/{dns-cross-before,dns-cross-after,dns-linux-before,dns-linux-after,dns-windows-after,driver-cross,runtime-cross,net-suite,corpus-codec,build-workspace,check,clippy,doctests,fmt,ledger-before,ledger-final,audit-before,audit-final}.log/.exit`; per-suite native/public output and codec outputs are retained under the WSL evidence directory and copied into this task's evidence folder before delivery.

Final acceptance completed **2026-12-03** (runs began 2026-12-02): **61/61** selected Linux network/TLS tests, consisting of22 native,38 public and1 provider test. Corpus **2406/0**; codec matrix **16/16** at O0/O2 GC/no-GC. Linux compiler SHA256 `5d4f11973d2c33da84d33b5b1b12972fbd3c422a5765c3a9f8544b4a6a7e7a5c`. All7638 host snapshot hashes and Linux copies remain identical after testing; `evidence/source-verify.log/.exit` checks every input on ext4. Per-artifact hashes are in `evidence/artifacts.sha256`; exact suite counts are in `acceptance-counts.json`.

The first combined corpus/codec runner exits1 solely because its shell comparator preserved CR characters in the original expected files. Provider and corpus both exit0 in that run. The initial codec outputs/logs are retained in `evidence/codec-crlf-first/` and `corpus-codec.log/.exit`. The corrected runner normalizes CRLF to LF, exactly as the existing Rust matrix does, and repeats all16 native executions; every raw process exit and normalized output comparison is0. The original expected files, compiler sources and runtime inputs remain unchanged. Final evidence is `codec-final.log/.exit` and `evidence/*-O[02]-*.{run.exit,exit,stdout,stderr}`.

Baseline and final Windows ledger both exit0: **OPEN=5, DRIFT=0, REGRESSION=0, ok=244**. Audit exit0. Windows DNS regression1/1, build (including frozen C), check, clippy, doctests and fmt pass. No failing validation remains. Delivery documentation is updated after the frozen source acceptance; no production compiler/runtime/library edit was necessary.
