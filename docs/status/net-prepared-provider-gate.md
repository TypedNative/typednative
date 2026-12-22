# std.net — prepared-provider full Windows gate

**Complete Windows gate passed: 2708/2708 tests, one existing ignored manual benchmark, 1208.156s. Corpus 2402/0; final ledger OPEN=5, DRIFT=0, REGRESSION=0, ok=242.** Tested immutable committed source:`b651593f`, 2026-12-02. No compiler, runtime, standard-library API or test assertion changes belong to this follow-up. Concurrent filesystem/AsPath/bound changes in the shared checkout are excluded from the source snapshot and the documentation commit.

The source archive is extracted under `target/net-gate/source`. Its 7, 629-file manifest SHA256 is `783d96c6ce0cb50506c4efe1ade1c132983e7a767edfd05b73ed59231db47e01`. Frozen compiler `target/net-gate/tn.exe` SHA256: `7c6720ad8148c48385c8dade982d3efe7b0bf1a25dbcf6d5895f44e5095ffbc9`.

```yaml
spec_ref: "Phase51 rev52 sections 2.25-2.32; TLS specification rev1; frozen; ENG-5/ENG-6.1"
files_changed:
  - path: docs/plans/phase-51-os-filesystem-process-library.md
    why: Reconcile informational TLS adoption/implementation prose; preserve normative rules and Partial classification.
  - path: docs/status/phase-51.md
    why: Label old proposal checkpoints and the implemented Windows/Linux TLS delivery consistently.
  - path: docs/design/net-provider-design.md
    why: Mark delivered address/error/deadline/split/options/DNS decisions implemented, distinguish the TLS dependency, and use the shipped API spelling.
  - path: docs/design/net-transport-authority-design.md
    why: Identify TLS as an implemented Transport consumer.
  - path: docs/status/net-tls-implementation.md
    why: Link this new gate while preserving historical acceptance and failures.
  - path: docs/status/io-codec-owning-input.md
    why: Link the subsequent gate without relabeling the original cold-build failures as passes.
  - path: docs/status/net-prepared-provider-gate.md
    why: Record exact source/tool/cache preparation, complete-run evidence and platform limits.
  - path: AGENTS.md
    why: Record both completed ledger runs and the gate evidence.
invariants_preserved:
  - TLS verification time is immutable and supplied by the application; no wall-clock fallback is introduced.
  - Original test deadlines, assertions, filters and ignored-test policy are retained in the complete run.
  - The direct socket engine remains separate from the lazily linked TLS provider.
  - LLVM is the gate backend; frozen codegen-c still builds, and no C differential is enabled.
  - Frozen normative rules and phase classifications are unchanged; documentation changes are status/prose only.
  - Historical failed and interrupted attempts remain recorded at their original source snapshots.
spec_gaps_found: []
tests_added: []
commands_run:
  - cmd: cargo build --workspace
    result: pass
    note: build.log/.exit; includes frozen codegen-c.
  - cmd: cargo check --workspace --all-targets
    result: pass
    note: check.log/.exit.
  - cmd: cargo clippy --workspace --all-targets --all-features -- -D warnings
    result: pass
    note: clippy.log/.exit.
  - cmd: cargo test --workspace --doc
    result: pass
    note: doctests.log/.exit.
  - cmd: cargo fmt --all -- --check
    result: pass
    note: fmt.log/.exit.
  - cmd: cargo nextest list --workspace --message-format json
    result: pass
    note: test-build.log/.exit and tests.json; compile the full test inventory before warmup.
  - cmd: cargo nextest run -p driver --test tls -E test(checked_configuration_gc) --test-threads 1
    result: pass
    note: 1/1, 105.843s; provider-warmup.log/.exit, same shell/environment/cache as full gate, original 180s subprocess limit.
  - cmd: python scripts/reverify_gaps.py --tn target/net-gate/tn.exe (initial)
    result: pass
    note: OPEN=5 DRIFT=0 REGRESSION=0 ok=242; ledger-before.log/.exit.
  - cmd: python scripts/audit_consolidate.py (initial)
    result: pass
    note: audit-before.log/.exit.
  - cmd: cargo nextest run --workspace --no-fail-fast --test-threads 8
    result: fail
    note: First prepared attempt2708 run, 2707 passed, 1 failed, 1 skipped; 1094.596s. One sidecar failed creating a directory with Windows error 19. All public/native TLS tests passed; nextest.log/.exit.
  - cmd: target/net-gate/tn.exe test tests
    result: pass
    note: First frozen-source corpus2402/0; corpus.log/.exit. Final retry evidence is recorded separately.
  - cmd: python scripts/reverify_gaps.py --tn target/net-gate/tn.exe (final)
    result: pass
    note: OPEN=5 DRIFT=0 REGRESSION=0 ok=242; ledger-final.log/.exit.
  - cmd: python scripts/audit_consolidate.py (final)
    result: pass
    note: audit-final.log/.exit.
  - cmd: python scripts/check_status.py --self-test; python scripts/check_status.py
    result: pass
    note: status-self.log/.exit and status.log/.exit; 1087 output assertions, 74 documented check-only fixtures, 0 pending; all banners/index/roadmap classifications agree.
  - cmd: cargo nextest run -p driver --test tls -E test(checked_configuration_gc) --test-threads 1 (dedicated scratch)
    result: pass
    note: 1/1, 21.178s; provider-warmup-retry.log/.exit, same-shell preparation for final complete run.
  - cmd: cargo nextest run --workspace --no-fail-fast --test-threads 8 (dedicated scratch)
    result: pass
    note: 2708/2708, 1 existing ignored benchmark, 1208.156s; nextest-retry.log/.exit. No internal retries, exclusions, changed assertions/deadlines or manual stopping.
  - cmd: target/net-gate/tn.exe test tests (dedicated scratch)
    result: pass
    note: 2402 passed, 0 failed; corpus-retry.log/.exit.
  - cmd: python scripts/reverify_gaps.py --tn target/net-gate/tn.exe (final retry)
    result: pass
    note: OPEN=5 DRIFT=0 REGRESSION=0 ok=242; ledger-retry.log/.exit.
  - cmd: python scripts/audit_consolidate.py (final retry)
    result: pass
    note: audit-retry.log/.exit.
metrics_exceeded: []
open_risks:
  - This follow-up is a Windows gate. Existing Linux acceptance remains evidence for its recorded source; no fresh Linux gate is claimed.
  - The conservative no-GC E2005 limitation still existed at this historical gate; its correction and fresh validation are recorded in docs/status/codec-no-gc-retention.md. This gate itself made no runtime/library change.
  - The first prepared run had one Windows error 19 directory-creation refusal. Its exact cause remains unestablished; fresh controls and the complete dedicated-scratch retry pass.
```

## Provider preparation

Portable Strawberry Perl 5.40.5.1 and JOM 1.1.4 remain under ignored `target/tls-build-tools`, without global installation. The SHA256-verified archives and publisher references are recorded in the [codec delivery](io-codec-owning-input.md). Absolute tool/source/cache paths and TN_TEST_JOBS=8 are saved in `target/net-gate/environment.ps1`.

Each prepared attempt keeps warmup and its complete workspace command in one PowerShell process. After workspace/test compilation, the unchanged public `checked_configuration_gc` test runs once through nextest to prepare the actual test-environment provider key. This avoids assuming that an auxiliary Cargo example and test child share the same fingerprinted environment. The full workspace run follows in that same process with the same provider directory and persistent cache. The isolated provider-cache test still builds its own private bundle with JOM as required by that test; no cached result is substituted for its assertions.

`provider-cache-before.json` records completed key `0ae834991648d90bf0c399a841fa32b266396919bf7cb5678bac9edd2e57c869`, including archive/header hashes and modification times, after warmup and before the full run reaches its TLS cases. The after-run inventory verifies the same single completed key, with every recorded file hash and modification time unchanged. All logs, exit files, source hashes and test inventory are under `target/net-gate`.

## Documentation reconciliation

The Phase51 TLS section now distinguishes its specification-only adoption from the later implemented and validated library. Its status page no longer presents Linux integration as missing. The provider decision table marks the shipped TCP/address/error/deadline/split/options/DNS decisions implemented; `listen` setup, one-time TcpSplit extraction and the separate OpenSSL dependency agree with the normative sections. Deferred async, multicast/Unix-domain and broader TLS profiles remain outside this change. Phase51 stays Partial for the broader phase; no status-classification or normative revision change is made.

The old codec gate remains2685/23 and is not relabeled. The separate complete successful outcome is recorded below after the command finished.


## First prepared attempt and controlled retry

The first prepared-provider full attempt finished **2708 run: 2707 passed, 1 failed, 1 skipped**, exit 100, 1094.596s. All 21 public TLS tests and the native TLS/configuration/metrics/provider tests passed in that complete invocation, with original deadlines; no test was manually stopped. Its one failure was run_pass_expected_sidecars: keywords_as_names could not create a build directory (E0803, Windows error 19, media write-protected). No generated-program output mismatch was observed for that case.

The case then passed isolated execution and three executions with the original LocalTemp/opencode/tn-runtime-cache root. Three additional fresh build+run controls used the original filename/build flags/cache root and matched the committed output exactly. Evidence: sidecar-isolated.log/.exit, sidecar-reproduction.json and sidecar-fresh-reproduction.json. The exact cause of the original filesystem refusal was not established; it is not silently attributed to compiler logic or antivirus.

A second complete run uses the repository-supported TN_TEST_SCRATCH override pointing to target/net-gate/scratch, a dedicated workspace location. No test code, deadline, oracle or full-run filter changes. The provider is primed again through nextest in that second run's shell before the full workspace command. Logs use provider-warmup-retry, nextest-retry, corpus-retry, ledger-retry and audit-retry. This environmental isolation and a full successful command, rather than isolated replays alone, are required before this delivery claims a green complete gate.

## Compiler artifact identity

The frozen compiler used by the ledger and public TLS checks is the recorded 7c6720ad artifact. Cargo's test build also produced b590f6f234e759770f71234694f6ce6b39bc7c3277c0bd58d63ac249d9eb6525 from the same immutable source. Their .text, .data, unwind and relocation sections are byte-identical; all 23 differing bytes are COFF/debug timestamps or the CodeView GUID, verified by parsing their PE headers (compiler-artifacts.json). No foreign AsPath implementation is embedded in either artifact.


## Reusable preparation order

With existing Perl/JOM tools, run preparation and the complete gate in the same shell. Absolute paths avoid working-directory-dependent tool and cache identities:

```powershell
$env:TN_TLS_PERL = '<absolute path to perl.exe>'
$env:TN_TLS_MAKE = '<absolute path to jom.exe>'
$env:TN_TLS_PROVIDER_DIR = '<absolute checkout>/third_party/tls'
$env:TN_RUNTIME_CACHE_DIR = '<absolute persistent native-cache directory>'
$env:TN_TEST_SCRATCH = '<absolute dedicated scratch directory>'
$env:TN_TEST_JOBS = '8'
cargo nextest run -p driver --test tls -E 'test(checked_configuration_gc)' --test-threads 1
cargo nextest run --workspace --no-fail-fast --test-threads 8
cargo test --workspace --doc
```

The warmup filter applies only to preparation. The subsequent complete command has no filter or retry option. Compiler/runtime/library code and test assertions are unchanged in this documentation follow-up; ENG-5.2 benchmarking and the opt-in frozen-C differential are not triggered. Linux results retain their historical scope.


## Final successful complete run

The dedicated-scratch attempt completed **2708/2708 passed**, one pre-existing ignored manual benchmark, exit 0, 1208.156s. All 21 public TLS cases and all 5 native engine/configuration/metrics/provider cases pass within that same complete workspace invocation. The previously failing complete sidecar sweep passes in 492.125s. This is a new complete green gate, not a combination of partial or isolated replays.

The final directive corpus is **2402/0**, exit 0. The final ledger is **OPEN=5, DRIFT=0, REGRESSION=0, ok=242**, exit 0; audit exits0. Both completed earlier ledger runs are retained and recorded in AGENTS.md. The only retry configuration change is the documented TN_TEST_SCRATCH location; source, assertions, deadlines, worker count and full-run selection are unchanged.

`source-verification.json` confirms all 7629 original committed inputs unchanged after the complete run, before documentation overlay. `provider-cache-after.json` confirms the primed single provider key and all file hashes/mtimes unchanged, proving reuse in the accepted environment. Tool versions are retained in tool-versions.log. Documentation status/link checks are recorded after applying only this reconciliation to the tested snapshot; broader phase state remains Partial.
