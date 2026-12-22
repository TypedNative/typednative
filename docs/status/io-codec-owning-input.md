# IO-CODEC-OWNING-INPUT and std.net documentation

The owning Decoder/Encoder constructors now consume their transport and codec. Loan analysis retains borrowed input through wrappers, interface erasure and Result payloads while permitting ownership transfer. The std.net design and TLS records now distinguish delivered functionality from historical proposals and feasibility probes. No frozen normative rule or phase classification changes.

```yaml
spec_ref: "Phase50 rev115 section6.3; Phase09 rev6; Phase54 rev18; Phase51 TLS contract; frozen"
files_changed:
  - path: crates/resolve/src/stdlib.rs
    why: Decoder/Encoder consume both owned constructor arguments.
  - path: crates/analyses/src/view_roots.rs
    why: Preserve external loans and distinguish consumed values; finite sticky subtree summaries bound recursive projections.
  - path: crates/analyses/src/mir_access.rs
    why: Supply canonical copy/ownership facts and begin synthetic destination loans after initialization.
  - path: crates/analyses/src/queries.rs
    why: Preserve aggregate loans through interface erasure.
  - path: crates/analyses/src/mir_loop_memory.rs
    why: Supply conservative empty value-kind facts to existing analysis.
  - path: crates/driver/tests/codegen.rs
    why: LLVM O0/O2 GC/no-GC lifetime, Drop, allocation-balance and ownership matrix.
  - path: tests/access and tests/layers
    why: Owning adapters, borrowed factories, error cleanup and lifetime rejection controls.
  - path: docs/ledger
    why: Close owning-input gap and add wrapped-result borrowed-owner guard.
  - path: docs/design/net-provider-design.md and docs/design/net-tls-design.md
    why: Reconcile implemented transport/TLS with historical design records.
  - path: docs/plans/net-tls-specification.md
    why: Correct informational provider prose without changing normative requirements.
  - path: docs/status/net-tls-implementation.md and AGENTS.md
    why: Link follow-up acceptance and record ledger runs.
invariants_preserved:
  - Owned inputs transfer once; borrowed inputs retain their external lifetime roots.
  - Unknown and sticky whole-root dependencies remain conservative; read permission is preserved.
  - Drop and no-GC allocation balance cover success, errors and failed construction.
  - At this historical snapshot, generic/dynamic no-GC E2005 rejection was preserved; the follow-up in docs/status/codec-no-gc-retention.md replaces that limitation with proven non-retention and escape guards.
  - TLS uses application-supplied verification time; native TLS behavior is unchanged.
  - Frozen phase classifications and C-backend policy remain unchanged.
spec_gaps_found: []
tests_added:
  - codec_owning_inputs_gc_and_no_gc driver matrix
  - encoding_owning_inputs and encoding_borrowed_factory run-pass fixtures with expected output
  - codec_adapter_borrowed_owner_move, codec_adapter_ownership, codec_adapter_use_after_move compile-fail fixtures
  - IO-CODEC-BORROWED-RESULT-LOAN deterministic ledger probe
  - Four sticky-root transfer/widening unit tests and capture_tags_preserve_sticky_broad_roots
commands_run:
  - cmd: cargo build --workspace
    result: pass
    note: Includes frozen codegen-c; build-current.log/.exit.
  - cmd: cargo check --workspace --all-targets
    result: pass
    note: check-current.log/.exit.
  - cmd: cargo clippy --workspace --all-targets --all-features -- -D warnings
    result: pass
    note: clippy-current.log/.exit.
  - cmd: cargo test --workspace --doc
    result: pass
    note: doctests-current.log/.exit.
  - cmd: cargo fmt --all -- --check
    result: pass
    note: fmt-current.log/.exit.
  - cmd: cargo test -p driver --test codegen codec_owning_inputs_gc_and_no_gc
    result: pass
    note: Final HEAD full-suite replay passes88.990s; 12 native runs plus16 diagnostic controls at O0/O2 GC/no-GC.
  - cmd: tn-current.exe test tests
    result: pass
    note: 2401 passed, 0 failed; corpus-current.log/.exit.
  - cmd: python scripts/reverify_gaps.py --tn tn-current.exe
    result: pass
    note: OPEN=5 DRIFT=0 REGRESSION=0 ok=242; ledger-current.log/.exit.
  - cmd: python scripts/audit_consolidate.py
    result: pass
    note: 61 phases, 762 gaps, 159 high, 194 RC mappings; audit-current.log/.exit.
  - cmd: python scripts/check_status.py --self-test; python scripts/check_status.py
    result: pass
    note: Parser self-tests and synchronized phase classifications pass.
  - cmd: cargo nextest run --workspace --no-fail-fast --test-threads 8
    result: fail
    note: 2708 run, 2685 passed, 23 failed, 1 skipped, 1910.533s. Twenty public TLS cold-build timeouts and three serial native provider builds stopped after passing JOM replays. No clean single full run claimed.
  - cmd: python target/codec-owning-input/benchmark_build.py; python target/codec-owning-input/benchmark_measure.py
    result: pass
    note: Twenty normalized LLVM modules and outputs match; two warmups plus five paired samples after tests. Ratios0.918-1.157 reflect short-sample variance with unchanged generated code; benchmark-measure-final.log/.exit and benchmark/results.json.
  - cmd: Existing public TLS test binary with TN_TEST_TN=tn-current.exe, JOM and --test-threads=2
    result: pass
    note: 21/21, 536.23s; tls-jom.log/.exit, original subprocess deadlines.
  - cmd: Existing native TLS, tls_configs, tls_metrics and tls_provider test binaries with JOM
    result: pass
    note: 1/1, 1/1, 2/2 and1/1; *-jom.log/.exit. Provider isolation replay127.66s.
  - cmd: Provider warmup with portable Perl and JOM
    result: pass
    note: provider-jom.log/.exit; no global tool installation.
  - cmd: Auxiliary nextest PATH-capture/typecheck attempt
    result: fail
    note: Cargo could not replace a running Windows tn.exe; tests did not start. Existing binaries and the frozen compiler are used for replays.
metrics_exceeded:
  - rule_id: ENG-3.4/ENG-3.6
    value: Existing analysis functions and compiler-test files exceed usual line targets.
    justification: Keep canonical ownership/view transfer and its validation matrix together; reuse type queries and Scratch-backed driver helpers.
open_risks:
  - Historical limitation, now fixed by docs/status/codec-no-gc-retention.md. The fixtures alloc_encoding_utf8 and encoding_erased_adapter originally retained conservative E2005 rejection without GC. The follow-up executes all four fixtures in both modes.
```

## Subsequent gate

A separate [prepared-provider gate record](net-prepared-provider-gate.md) records the new full Windows acceptance attempt. The20 cold-build timeouts and three interrupted serial builds below remain the results of this codec delivery snapshot; they are not rewritten as passes.

## Cause and controls

Implicit read constructor parameters were moved into owning fields, causing E2510. Simply consuming the arguments exposed incorrect provenance for consumed values and borrowed wrappers. The correction retains external roots through construction, interface erasure and Result extraction, while transferring self-owned storage away from its old local. Independent pointer-free Copyable arguments do not lend their slots. Unknown and summarized dependencies remain conservative.

The owning fixture asserts four reader drops, four writer drops, eight codec drops and three bytes written. It covers success, transport/codec errors and deterministic SizeOverflow construction failure. Without GC it also runs under core.testing.assert_no_leak. The returned borrowed factory remains valid while its caller-owned input lives; moving that owner too early rejects E1103. E2510 and E0801 controls remain. Existing slice reassignment tests prevented an overly broad initialization exemption: only the first destination definition receives the exemption.

Retaining payload loans initially exposed non-convergence on recursive class projections. The intermediate probe exceeded five seconds versus0.062s baseline. Sticky whole-root summaries widen ancestor/descendant joins and cannot be narrowed by later projection; disjoint fields remain precise and root identity/permission remain known. Consuming rebases preserve broad dependencies; closure tagging carries the marker. Four transfer/widening unit tests and one capture-tagging test guard the correction. The original corrected probe took0.273s; classes78, access143 and layers236 passed before interruption.

## Source scope and recreated evidence

Original baseline HEAD was `392183e7`; historical acceptance recorded corpus2394/0 and ledger5/240 with compiler SHA256 `30c2c9ae9de2e7a8f738dcae861cce9991daf889e530e27530d5497beee781d4`. The original target artifacts were absent on resume; no original full-nextest completion or benchmark result is claimed.

Concurrent fs/process commits advanced HEAD to `a6301ded`. The resumed shared-tree corpus collected two new enum fixtures during foreign parser/type-checker/pretty edits and failed. Shared-tree clippy encountered a foreign pattern diagnostic lint. Those edits and fs-design documents are excluded from this delivery.

For acceptance, `git archive a6301ded` was extracted under `target/codec-owning-input/acceptance-source`; only the six codec Rust files, new codec fixtures and ledger files were overlaid. `acceptance-overlay.json` records16 files. Snapshot manifest:7600 files, SHA256 `196459269cc404fe1854c7d85af8ad3978dd3c7b9cca737a664e3f46709a2990` (`source-manifest-stable.json`). No Git worktree or branch was created.

Frozen acceptance compiler: `tn-stable.exe`, SHA256 `7e78190b9207b66384abfe3439324aec2c2390ca4b5fc83494f673f0ccb3cbd9`. Pristine current-HEAD baseline: `tn-baseline-head.exe`, SHA256 `76f697215f165b479c77e5d10f5e87f98f2115991eb0ca1bb8dcb3e139a7d616`. Fresh before/after probes reproduce E2510-to-success for owning input and acceptance-to-E1103 for the borrowed-result guard. Probe contents are copied to a valid module filename `probe.tn` before invoking the compiler.

The first immutable ledger attempt failed on scratch-directory permissions; the retry outside the sandbox passed. Every completed replay was recorded in AGENTS.md. Fresh logs and exit codes use `*-stable` / `ledger-stable-retry` names under the recreated target directory.

## TLS environment and ECS comparison

The provider was rebuilt using portable Strawberry Perl5.40.5.1. Archive SHA256 `6619fe7eeef921ccddb4aac3972fb602a0c690a3074205b863ade998d7bc79a6` matches the [publisher release manifest](https://strawberryperl.com/releases.json). It resides only under ignored `target/tls-build-tools`, with no global installation. This removes the missing-Perl blocker recorded by the concurrent fs/process session. Application-controlled TLS verification time remains unchanged.

ECS uses ten stock workloads in GC/no-GC, pristine `a6301ded` against this snapshot. All20 LLVM modules match after removing debug information and alpha-normalizing identified type names. Timing uses two warmups and five randomized paired samples after the test suites finish. All20 output signatures match. After/before median ratios range0.918-1.157; timings vary in both directions while every normalized LLVM module is identical. Raw samples are in benchmark/results.json and benchmark-measure-final.log/.exit; no runtime optimization or speedup is claimed.


## Final HEAD integration

The previous immutable full nextest run was interrupted without a final result; its partial passes are not a clean full-workspace gate. Subsequent concurrent changes were committed independently through `fdd8c271`, leaving only the requested codec work uncommitted. Final gates were restarted on that HEAD plus this correction.

Current frozen compiler: `tn-current.exe`, SHA256 `66eb0d08108a60da02c255dca9c8b869c4883ae14c7c3827aa08ad0d4f28f379`. Manifest `source-manifest-current.json`:6593 compiler/runtime/test inputs, SHA256 `97d285fff68b1ba33649ac605d45f4a82c2fce476188f8beee233e03cc03d092`. Build/check/clippy/doctests/fmt pass. Final ledger exits0: **OPEN=5, DRIFT=0, REGRESSION=0, ok=242**; audit/status pass. The extra two closed controls belong to the intervening committed work, not this codec correction. The frozen-source corpus passes **2401/0**. Full nextest and final timing results appear below; logs use `*-current` names.


## Windows provider cold-build follow-up

The current full run hit180s subprocess build timeouts in public TLS cases while multiple cold nmake provider builds ran concurrently. The public typecheck control passed; no failing TLS runtime output was observed in those timed-out builds. Original full-run failures remain recorded; a clean single full-workspace run is not claimed from partial results.

The auxiliary PATH-capture/typecheck attempt (`tls-env-check.log`) failed before tests because Cargo tried replacing a Windows tn.exe that was still running. Replays therefore use existing test binaries directly and `TN_TEST_TN=tn-current.exe`, avoiding replacement of the compiler in use. No test deadline, assertion or TLS application-time rule was changed.

Portable JOM1.1.4 was restored under ignored target/tls-build-tools. Archive SHA256 `d533c1ef49214229681e90196ed2094691e8c4a0a0bef0b2c901debcb562682b` matches the [Qt publisher record](https://download.qt.io/official_releases/jom/jom_1_1_4.zip.mirrorlist). Provider warmup completes with JOM in the direct replay environment (`provider-jom.log/.exit`). Two redundant serial auxiliary builds were stopped after that successful warmup; they are not claimed as successful checks. Public21 and native/config/metrics/provider replays use the same frozen compiler and original test limits; their final outcomes are recorded below.

The compiler input manifest remains semantically unchanged: crates/codegen-llvm/src/types.rs had only a CRLF/LF conversion during concurrent work, verified against the original hash after line-ending normalization. A subsequent foreign AsPath fixture and fs-design edits are excluded from this commit and are not included in the recorded initial corpus inventory.


## Final outcome

The complete attempt finished with **2708 run:2685 passed, 23 failed, 1 skipped**, exit100, 1910.533s. Twenty public TLS cases exceeded their180s build deadline during concurrent cold nmake builds. Three remaining serial native-provider builds were deliberately stopped only after the corresponding unchanged tests passed with JOM; they count as failures of this attempt, not passes. The independent provider-isolation test passed in the full attempt (617.294s). No clean single all-green full-workspace run is claimed.

Replays with the prepared JOM provider pass: public TLS **21/21** (536.23s), native engine **1/1** (12.21s), native configuration **1/1** (8.14s), metrics **2/2** (38.68s), provider isolation **1/1** (127.66s). Original deadlines and assertions are preserved. All affected tests therefore have successful unchanged replays; the full-attempt failures remain visible in nextest-current.log.

The final paired ECS measurement began after both the full attempt and public TLS replay ended. All20 outputs and normalized LLVM modules match; five paired measurements per variant are retained. Ratios0.918-1.157 are timing variance with identical generated code, not evidence of a compiler-produced runtime regression.

The accepted compiler/source scope is parent fdd8c271 plus the codec correction. Parent advanced independently to a12d4203 (a borrowed PathSlice fixture); later uncommitted Phase51 rev53 AsPath/filesystem changes and BOUND-INT-LITERAL-UNCHECKED registration are excluded from this codec commit. Shared stdlib/ledger files are staged by codec-specific changes only. They remain present in the working tree for their owner. The recorded ledger result5/242 applies to the validated codec snapshot, not to those later foreign registrations.
