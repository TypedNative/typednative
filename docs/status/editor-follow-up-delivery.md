# Editor follow-up — 2026-11-29

This delivery follows Phase56 rev79's uncommitted editor parity changes. It adds grouped test discovery, cancellation isolation and a real VS Code Extension Host smoke. No commit, installation into the user's profile, or publication is performed.

```yaml
spec_ref: "Phase 56 rev80 (draft), Phase32 grouped attributes; ENG-1/2/4/5/6"
files_changed:
  - path: "crates/diag/src/cancel.rs"
    why: "Per-generation cancellation tokens bound to the compiler thread; independent default contexts and restoration after nested calls/panics."
  - path: "crates/resolve/src/loader.rs"
    why: "Do not cache a cancelled parser prefix; retain node-id high-water mark."
  - path: "tools/lsp/src/worker.rs; tools/lsp/src/server.rs; tools/lsp/tests/stdio.rs"
    why: "Fresh tokens per generation, progress-owner routing, stale-cancel rejection, cancellation/recovery and two-project isolation."
  - path: "editors/vscode/src/testing.ts; editors/vscode/src/test/testing.test.ts"
    why: "Flatten grouped attributes in lexical order while preserving exact custom names and compiler-owned eligibility checks."
  - path: "editors/vscode/src/host-test/index.ts; editors/vscode/scripts/test-host.mjs; editors/vscode/package.json; editors/vscode/.vscodeignore"
    why: "Run actual VS Code provider checks with isolated profile/extensions/workspace and no new dependency; exclude compiled host tests from the extension package."
  - path: "editors/vscode/README.md; docs/plans/{CHANGELOG,phase-56-editor-tooling,README}.md; docs/IMPLEMENTATION_PLAN.md; docs/design/lsp-tooling.md; docs/status/phase-56.md; AGENTS.md; docs/superpowers/plans/2026-11-29-editor-follow-up.md"
    why: "Record changed cancellation contract, grouped discovery, reproducible host command, status and actual gate evidence."
invariants_preserved:
  - "No language semantics, native test eligibility, ABI, runtime, backend or external dependency change."
  - "A cancel affects only the currently owning project/generation; other projects and later generations retain their tokens."
  - "Edit supersession preserves coherent-front-end fallback for incomplete-buffer completion."
  - "Cancelled parser output cannot become a reusable parse cache entry."
  - "Real host testing uses a separate profile and fixture workspace, preserving the user's VS Code settings and extensions."
spec_gaps_found: []
tests_added:
  - "Four grouped discovery cases: nested/named groups and ranges, attribute ordering/arguments, comments/literals, invalid names."
  - "Independent compiler threads, external token cancellation and nested context restoration after panic."
  - "Cancelled parse cache recovery against identical source bytes."
  - "Worker replacement ignores stale cancellation; real stdio cancellation of A survives B starting and leaves B unaffected."
  - "Eight real Extension Host checks: activation, hover/definition, completion, rename, formatting/idempotence, diagnostic edit/clear, untitled lifecycle, server restart."
commands_run:
  - cmd: "npm test (editors/vscode)"
    result: "pass"
    note: "34/34, exit 0"
  - cmd: "npm run test:host (sandbox)"
    result: "fail"
    note: "Electron exited 2147483651 (0x80000003) before host tests; no host report. Artifacts target/vscode-host-tests/run-gReDRS."
  - cmd: "npm run test:host (outside sandbox, isolated profile)"
    result: "pass"
    note: "8/8 real-provider flows, exit 0; installed VS Code 1.147.0. Evidence target/vscode-host-tests/run-tEO73e/results.json and host.log; no downloads."
  - cmd: "cargo nextest run --workspace --no-fail-fast (outside sandbox; repository-local TN_TEST_SCRATCH)"
    result: "pass"
    note: "2501/2501, 0 skipped, 13 slow, exit 0; 660.754 s. One complete clean run; no concurrent rebuild of running test binaries. Evidence target/editor-follow-up-nextest.log."
  - cmd: "cargo test --manifest-path tools/Cargo.toml -p typednative-lsp (repository-local TN_TEST_SCRATCH)"
    result: "pass"
    note: "118/118, exit 0; target/editor-follow-up-lsp-final.log"
  - cmd: "cargo test -p diag"
    result: "pass"
    note: "19/19, exit 0"
  - cmd: "cargo test -p resolve a_cancelled_parse_does_not_poison_the_next_analysis"
    result: "pass"
    note: "1/1; RED failed with 0 cached items instead of 2, GREEN passes."
  - cmd: "cargo check --workspace --all-targets"
    result: "pass"
    note: "exit 0"
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "exit 0"
  - cmd: "cargo clippy --manifest-path tools/Cargo.toml --workspace --all-targets --all-features -- -D warnings"
    result: "pass"
    note: "exit 0"
  - cmd: "cargo build -p driver -p codegen-c"
    result: "pass"
    note: "exit 0; C build only, no differential requested"
  - cmd: "target/debug/tn.exe test tests"
    result: "pass"
    note: "2344 passed, 0 failed"
  - cmd: "cargo test --workspace --doc"
    result: "pass"
    note: "exit 0; one pre-existing ignored doctest"
  - cmd: "python scripts/reverify_gaps.py"
    result: "pass"
    note: "OPEN=3 DRIFT=0 REGRESSION=0 ok=218; A41-15, A54-19 and PERF-OWNER-COPY-INDEX remain open; recorded in AGENTS.md."
  - cmd: "cargo fmt --all -- --check; cargo fmt --manifest-path tools/Cargo.toml --all -- --check"
    result: "pass"
    note: "both exit 0"
  - cmd: "python scripts/audit_consolidate.py"
    result: "pass"
    note: "exit 0; phases=61 gaps=762 alta=159 diag_rows=81 rc_mapped=194"
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "self-test passed; initial 1066 asserted/74 check-only/0 pending; final status check 1068 asserted/74 check-only/0 pending after concurrent Deque fixtures appeared; banner/index/roadmap agree"
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "The host runner and stdio end-to-end scenarios exceed the function-length guideline."
    justification: "Sequential protocol/host checks use the existing procedural test harness; named checks retain specific failures without production test hooks."
open_risks:
  - "Concurrent unrelated Deque additions to crates/resolve/src/stdlib.rs and tests/layers/collections_deque.*, tests/no_gc/deque_release.* arrived after the tested binaries were built; they were preserved and are outside this validation snapshot."
  - "The real host runner currently targets Windows and installed VS Code; native-debugger UI and visual Test Explorer/TextMate inspection are not claimed."
```

RED/GREEN evidence: four grouped discovery regressions failed before the fix; all 34 Node tests now pass. The old process-wide flag let a second analysis clear the first's cancellation; both the two-thread unit and two-project stdio scenario reproduced it before the token change. The cache regression showed that a cancelled empty AST was reused on the next parse; the guard fixes that case.

Integration initially tried cancelling superseded edits automatically. Four existing LSP tests then failed because an initial coherent analysis was abandoned before incomplete-buffer completion could retain it. That extra behavior was removed; ordinary edit supersession keeps the previous generation-gating semantics. A subsequent legacy progress-cancel test exposed an ambiguous fixture: both `initialized` and `didOpen` scheduled generations, while the test assumed the first visible token named the latest generation. Its root URI now starts with no selected input, so `didOpen` owns the single generation. Assertions, cancellation timeout and recovery checks are unchanged; the separate new multi-root test covers cancellation of an initial root analysis.

Independent source review found no material defects in token binding/restoration, owner routing, grouped discovery, isolated host failure reporting or the cancelled-parse cache guard.

Final verification: one full native workspace nextest run passed 2501/2501 (exit0, no skipped tests); LSP118/118, extension34/34, real host8/8, language corpus2344/2344. Workspace/tools fmt and clippy, workspace check, driver/frozen-C build, doctests and status/self-test all pass. Gap re-verification remains OPEN=3 DRIFT=0 REGRESSION=0 ok=218, recorded in AGENTS.md. The earlier rev79 full-run environment failures are historical; this rev80 run is a new complete clean pass. No commit or publication.

Concurrent workspace note: `stdlib.rs` gained unrelated Phase50rev113 Deque code at 04:33:27 UTC, and its two fixtures at 04:33:55/04:34:10 UTC; the tested compiler and LSP binaries were built at 04:20:16/04:19:31 UTC. Those additions were not edited or reverted here, and the clean 2501-test gate and 2344-case language run do not certify them. The final status checker sees their two additional asserted fixtures (1068 rather than the initial 1066).
