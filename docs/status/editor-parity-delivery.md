# Editor parity corrections — 2026-11-28

Phase 56 revision 79 corrects protocol routing/encoding and editor queries/client integration. Language semantics, compiler ABI, backends and the phase's Partial classification are preserved. No commit, push or extension publication is authorized or performed.

```yaml
spec_ref: "Phase 56 rev 79, draft; ENG-1/2/4/5/6"
files_changed:
  - path: "tools/lsp/src/server.rs; tools/lsp/tests/protocol.rs"
    why: "Numeric semantic-token deltas, project/generation-scoped hierarchy routing, optional setting reset and non-file hierarchy registration."
  - path: "crates/analysis/src/{ast_walk,completion,hierarchy,highlight,inlay,navigation,query,signature}.rs; crates/analysis/tests/query_regressions.rs"
    why: "Source identity in position queries, traversal of try/else residuals, grouped-attribute hover and regression coverage."
  - path: "editors/vscode/src/{extension,debug,debugConfig,testing}.ts; editors/vscode/src/test/{client,debugConfig,grammar,testing}.test.ts"
    why: "Virtual-document sync, internal-document exclusion, watcher disposal, absolute debug paths and faithful lexical test discovery."
  - path: "editors/vscode/package.json; editors/vscode/syntaxes/typednative.tmLanguage.json; editors/vscode/README.md"
    why: "Trusted budget setting, comment/import grammar and current support documentation."
  - path: "docs/plans/{CHANGELOG,phase-56-editor-tooling,README}.md; docs/IMPLEMENTATION_PLAN.md; docs/status/phase-56.md; AGENTS.md; docs/superpowers/plans/2026-11-28-editor-parity-fixes.md"
    why: "Record revision, synchronized status, execution plan and required gap run."
invariants_preserved:
  - "The compiler remains the authority for language semantics and diagnostics."
  - "No new dependency or backend/runtime/ABI change."
  - "Generated/internal reference documents never become analysis inputs."
  - "Stale or malformed hierarchy keys cannot select another project's definition."
spec_gaps_found: []
tests_added:
  - "Semantic-token wire-array reconstruction after insertion, replacement, deletion and no change."
  - "Hierarchy follow-up routing across two projects; stale/malformed and removed/recreated folder keys are rejected."
  - "Initial project diagnostics are published only after the initialized handshake."
  - "Source-sensitive editor queries and try/else residual expression/block coverage."
  - "Group-attribute hover, including nested groups and comment/string controls."
  - "VS Code virtual-document synchronization, watcher cleanup, debug paths, test discovery and grammar rules."
commands_run:
  - cmd: "cargo test --manifest-path tools/Cargo.toml -p typednative-lsp (TN_TEST_SCRATCH=<repo>/target/lsp-review-scratch)"
    result: "pass"
    note: "116 passed, 0 failed, exit 0; includes 53 protocol tests, corpus, session and stdio tests. Final log: target/lsp-parity-v79-final.log."
  - cmd: "cargo nextest run --workspace --no-fail-fast"
    result: "fail"
    note: "967.072 s; 2496 attempted: 2472 passed, 4 failed, 20 exec failed, 0 skipped. All 20 exec failures were Windows os error 32 (file in use). OS failures: driver::os_confinement::{paths_links_and_devices_never_leave_the_confined_root,replaced_components_and_open_renames_keep_their_objects}, driver::os_dir::dir_operations_and_one_shot_helpers_work_end_to_end, runtime-c::os_files::the_os_file_layer_opens_reads_writes_and_refuses_what_it_must."
  - cmd: "cargo nextest run -p analysis --no-fail-fast"
    result: "pass"
    note: "202/202, 0 skipped, exit 0, 5.558 s; no concurrent compilation of these test binaries; covers all 20 blocked starts and all final analysis regressions."
  - cmd: "cargo nextest run -p driver -p runtime-c --no-fail-fast -E 'binary(os_confinement) | binary(os_dir) | binary(os_files)' (outside sandbox; scratch inside repository target)"
    result: "pass"
    note: "4/4, 0 skipped, exit 0, 5.386 s; runtime and filesystem test sources unchanged."
  - cmd: "cargo test -p analysis (repository-local scratch; RUST_MIN_STACK=268435456)"
    result: "pass"
    note: "202 passed, exit 0; includes all final 14 new analysis regressions."
  - cmd: "cargo run -q -p driver -- test tests"
    result: "pass"
    note: "2344 passed, 0 failed; exit 0"
  - cmd: "cargo test --workspace --doc"
    result: "pass"
    note: "exit 0; one pre-existing ignored doctest"
  - cmd: "cargo fmt --all -- --check; cargo fmt --manifest-path tools/Cargo.toml --all -- --check"
    result: "pass"
    note: "Both exit 0"
  - cmd: "npm test (editors/vscode)"
    result: "pass"
    note: "30 passed, 0 failed."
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
    note: "Finished successfully; C compilation only, differential disabled as required."
  - cmd: "python scripts/reverify_gaps.py"
    result: "pass"
    note: "OPEN=3 DRIFT=0 REGRESSION=0 ok=218; A41-15, A54-19, PERF-OWNER-COPY-INDEX remain open."
  - cmd: "python scripts/audit_consolidate.py"
    result: "pass"
    note: "exit 0; phases=61 gaps=762 alta=159 diag_rows=81 rc_mapped=194"
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: "pass"
    note: "Parser self-test passed; 1066 asserted/74 check-only/0 pending; banners/index/roadmap agree."
metrics_exceeded:
  - rule_id: "ENG-3.4"
    value: "The protocol lifecycle regression exceeds the 50–80 line function guideline."
    justification: "One two-project fixture verifies chained call/type queries, stale keys, malformed keys and folder removal/recreation end to end; existing protocol tests use the same in-place harness pattern."
open_risks:
  - "The full nextest invocation was not clean: Windows locks prevented 20 starts and the sandbox blocked 4 OS cases. The final analysis package and OS cases all passed their separate replays; no clean single full-workspace replay is claimed."
  - "No interactive VS Code Extension Host, TextMate rendering or native debugger session was run."
  - "Cargo reports pre-existing sandbox hard-link cache fallbacks; no Rust lint failure."
```

The new delta reconstruction, multi-project hierarchy and optional-setting tests failed on the old server and passed after the fixes. Analysis and extension regressions also use RED/GREEN checks. Final validation includes the complete LSP suite and the separately identified workspace replays below.

Review found one additional lifecycle case: a removed/recreated workspace folder reused generation 1. The extended protocol regression failed by returning `Ccaller` for the saved `Btarget` key. A server-wide monotonic generation allocator fixes it without retaining deleted projects.

Two post-lifecycle LSP runs (parallel, then serial) each had 50/51 protocol tests pass and a 20-second timeout in `a_multi_root_workspace_analyzes_every_folder`. The exact isolated replay passed (1.11 s), but that did not establish a load-only cause. Investigation found the initialization race: the pinned protocol client suppresses notifications before the initialize future returns, while initial workers could already publish and cache diagnostics. The new `initial_analysis_waits_for_the_initialized_notification` regression failed on the old code with an early notification. Initial analysis now starts at the end of `initialized`, after registration/progress setup, using current inputs only for projects not already scheduled. Protocol helpers now complete the actual handshake; existing assertions and timeouts are unchanged. Final LSP validation passed 116/116, including the unchanged multi-root test and both new initialization cases.

Independent code review found the folder recreation case above; it was reproduced before correction. The reviewer then found no additional material defect in the bounded analysis/client review and confirmed the monotonic allocator covers every analysis allocation site. Focused independent extension checks passed 29/29; the main extension suite independently passed 30/30.

Early configuration coverage: a draft fixture initially expected a no-GC diagnostic from an unused class declaration; it was corrected to construct and use the class. With that valid fixture, temporarily removing input preparation reproduced the missing diagnostic (exit 101); restoring the final implementation passed (exit 0, 0.02 s). `initialize` now prepares every selected folder/default worker input without starting analysis; `initialized` schedules only projects not already scheduled. This also preserves configuration/document events received while capability setup is pending. The final source review found no blocker.

The initial full-workspace nextest snapshot contained 13 added analysis cases; the final package replay includes the last source-sensitive integration regression as well (14 added analysis cases total). No full-workspace single-run clean result is claimed.

Final delivery: workspace and tools fmt checks, workspace check/clippy and tools clippy all pass; status checker/self-test agree. The language corpus passes 2344/2344. The gap ledger remains OPEN=3, DRIFT=0, REGRESSION=0, ok=218. Changes remain uncommitted and unpublished. Interactive Extension Host, visual TextMate rendering and native-debugger UI validation remain manual.
