# Editor parity — eight-group delivery

The eight requested feature groups are implemented and verified. Phase56 remains **Partial** for its broader documented limits; this delivery does not promise future language syntax or every debugger engine behavior.

| Requested group | Delivered behavior and evidence |
| --- | --- |
| Extension completion | Checker-owned receiver specialization, `where`/visibility filtering, instantiated details, enum extensions and checked metadata members; completion parity tests and inherited const-base native fixtures. |
| Remote projects | Provider enumeration, manifests/locks/dependencies, explicit directories, original URIs and open-buffer precedence; package/protocol tests and actual remote host5/5. |
| File/folder operations | Import edits, `didRenameFiles`, buffer/root relocation and reanalysis; actual file/folder/root host4/4, including early document-open/root-registration ordering. |
| Test Explorer | Persistent hash-validated discovery, continuous Run, retained native Debug and measured executable-line Coverage; extension104/104, native artifact7/7 and real test-profile host6/6. |
| Native debugger | Addressed aggregate/string values, packed/overaligned layout, lexical scopes, optimized source stops and threads; current mandatory-LLDB6/6, real VS Code5/5 and actual POSIX GDB5/5 evidence. |
| Inner cancellation | Sampled HIR/MIR/item/helper checkpoints, project-local active/queued ownership and cache recovery; deterministic helper/worker/stdio tests. Visit bounds are not wall-clock deadlines. |
| Explanations/actions |354 explicit audited explanations, substantive emission-family descriptions and extension direct-import fixes; current catalogue6/6 plus action/provenance regressions. |
| Generated navigation | Read-only checked content, exact URI/ranges, references and hierarchies scoped by owner/generation; actual local host9/9. Generated output watcher events no longer invalidate their own source; closed virtual diagnostics retire in workspace pulls. |

The complete workspace run passed2621/2621 (one intentionally ignored manual latency measurement), the language corpus2357/0 and frozen compiler probes219/0 drift/0 regressions. Those broad results apply to their recorded snapshot. Later unrelated cancellation/network/runtime changes were preserved and separately rechecked for the affected editor paths: current native13/13, coverage logger1/1, extension104/104 and actual native/test-profile sessions. They are not represented as a new whole-workspace pass.

Earlier failed integration attempts below are historical evidence; their corresponding fixes and final acceptance are recorded explicitly.
Plan: [2026-11-29-editor-remaining-parity.md](../superpowers/plans/2026-11-29-editor-remaining-parity.md).

```yaml
spec_ref: "Phase 56 rev81 draft; Phase 08 rev20 frozen; applicable language extension/test phases"
files_changed:
  - path: crates/analysis/src/file_ops.rs
    why: "Module/folder batch moves use component-aware prefixes and the most specific simultaneous mapping."
  - path: crates/analysis/src/overlay.rs
    why: "Consistent missing-path spelling, overlay enumeration and exact-case virtual module lookup."
  - path: crates/analysis/src/frontend.rs
    why: "Resolve overlay-only sibling modules without creating files."
  - path: crates/resolve/src/loader.rs
    why: "Expose the existing namespace-root mapping before checking physical file existence."
  - path: tools/lsp/src/server.rs
    why: "Folder/file notifications, generation invalidation and remote-root snapshots/lifecycle."
  - path: tools/lsp/src/remote.rs
    why: "Validate remote URI containment and source-path identity before snapshot mutation."
  - path: tools/lsp/src/session.rs
    why: "Batch import edits and workspace diagnostics over overlay-only sources."
  - path: tools/lsp/src/worker.rs
    why: "Order removed-URI clears before the owning worker's new publications."
  - path: editors/vscode/src/remoteWorkspace.ts
    why: "Client filesystem snapshots, nested root ownership, generations and cancellation."
invariants_preserved:
  - "No remote source text is materialized on disk."
  - "Open buffer text overrides remote disk snapshots; invalid snapshots mutate nothing."
  - "No new language rule is inferred from completion or debugger display behavior."
  - "A cancelled pass cannot publish or cache partial semantic products."
  - "No commit or publication is authorized. Existing uncommitted work is preserved."
spec_gaps_found:
  - description: "Phase08 section5.8 retained rev10 scalar-only/LineTablesOnly prose contradicting its own rev11-19 rules."
    marker: "Phase08rev20 CHANGELOG and revised P08.5.8 through P08.5.8d"
    resolution_chosen: "Reconcile with later revisions explicitly; add addressed-value and canonical-layout contracts before implementation."
  - description: "P43.13.2 claimed aliases preserve IDs and simultaneously make distinct logical modules; contradicted its one-file identity invariants and Phase44."
    marker: "Phase43rev18 CHANGELOG/P43.13.2"
    resolution_chosen: "Explicit provider+source equivalence shares declarations; distinct package/product owners remain separate; unknown loaders do not guess."
tests_added:
  - "analysis file_ops: nested folder move and sibling-prefix exclusion"
  - "analysis overlay_imports: virtual siblings, removed-source invalidation and exact case"
  - "LSP protocol: multi-project folder batch, moved unsaved buffer and post-move definition URI"
  - "LSP remote_workspace: sibling definitions/unopened diagnostics, stale and invalid snapshots, buffer/close/root lifecycle"
  - "Deterministic HIR/MIR/query cancellation and Project/Session cache recovery (target/editor-cancel/delivery.json)"
  - "Completion parity: 27 focused tests, 397 analysis/ty tests and 8 native O0/O2 GC/no-GC executions (target/editor-completion/completion-delivery.yaml)"
  - "Remote client provider lifecycle tests: 15 passed before broader integration"
commands_run:
  - cmd: "Current compiler gap probes and final generated-output exclusion"
    result: pass
    note: "Compiler e7b00a4e:ledger-acceptance-current.exit0;OPEN3/DRIFT0/REGRESSION0/ok219. extension-final-output-exclusion104/104;compiler outputs neither discover tests nor queue continuous runs. Current diagnostic catalogue6/6;no generic explanation fallback. All current acceptance source inputs are archived by hash."
  - cmd: "Final LSP and actual Extension Host acceptance after watcher/close/root-registration fixes"
    result: pass
    note: "tools-delivery-acceptance.exit0;157/157. acceptance-clippy/fmt0. Actual server0ed5ea9a:local9 run-EVZol7,remote5 run-48kKb3,rename4 run-pwHIhc. Required-LLDB current compiler e7b00a4e:debug6/artifact7/logger1,extension104,Test Explorer6 run-xnfhOL,native VSCode5 run-IxG72C. Sources3885 unchanged during current acceptance (native-accepted-inputs.json)."
  - cmd: "Generated output watcher and closed/early-open URI regressions"
    result: pass
    note: "RED:generated-watch-red/protocol-red,closed-workspace-pull-red,early-remote-root-red and retired-catalogue-red. GREEN:full157 tests,client6 andactual9+5+4. Source edits still expire old virtual URIs; a reopened or newly catalogued URI no longer receives an empty retirement report."
  - cmd: "Final outside-sandbox workspace nextest and frozen compiler gap probes"
    result: pass
    note: "nextest-final-host.exit0;2621/2621,654.433s,1 intentionally ignored completion_query_latency benchmark. ledger-final.exit0;OPEN3/DRIFT0/REGRESSION0/ok219. This complete workspace snapshot predates subsequent unrelated CancelToken/stdlib/runtime/os_process changes. Do not present it as a broad pass of those later files."
  - cmd: "Post-concurrent runtime editor/native recertification"
    result: pass
    note: "Compiler f4399fa8;extension103/103;actual Test Explorer Debug/Coverage6/6 run-OXQvbb;native6+artifact7 with explicit TN_LLDB_EXE and TN_REQUIRE_DEBUGGER=1;runtime coverage1/1. Current LSP tools155/155 after clippy repairs; no new production compiler edits by this task."
  - cmd: "Post-clippy/current-stdlib actual generated Extension Host"
    result: fail
    note: "Server51a97905/compiler f4399fa8;run-i0O7cU passed5 checks then generated references timed out: virtual document became empty at version2 after initially opening checked content. Remote5/5 run-7z4paP and rename4/4 run-haeWCB pass. Investigating generation invalidation/client event ordering; no host assertion weakened."
  - cmd: "Final frozen compiler/server Extension Host matrix"
    result: pass
    note: "Compiler ab8a5054/server c5b092dc. Actual VS Code1.147: generated9/9 run-qAwxnb, remote5/5 run-j84xFu, remote rename4/4 run-pu3a1E, Test Explorer Debug/Coverage6/6 run-4k0u5d, native struct/string/step5/5 run-n91yMC. Fresh extension suite103/103,0 skipped outside sandbox. Initial restricted host exits before report/CIM refusal are environmental failures retained separately."
  - cmd: "cargo test --manifest-path tools/Cargo.toml --workspace (final missing-directory fix)"
    result: pass
    note: "tools-final-untitled.exit0;155/155,0 ignored. Original untitled wire rename now passes unchanged; Session additionally asserts normalized/un-normalized aliases produce identical rename plans."
  - cmd: "cargo test -p analysis --test remote_packages --test generated_navigation"
    result: pass
    note: "final-provenance-package-tests.exit0;18 remote/package tests and11 generated/provenance tests. Includes missing parent/source ownership and ordinary-filename Product exclusion from workspace symbols."
  - cmd: "Direct frozen os_confinement/os_dir/runtime-c os_files test binaries outside sandbox"
    result: pass
    note: "os-host-direct.exit0;4/4 tests. Sandbox failures included refused junction creation; direct outside-sandbox execution uses existing binaries without Cargo/rebuilding active tests. Original broad failures are retained."
  - cmd: "python scripts/reverify_gaps.py --tn target/editor-remaining/debug/tn.exe"
    result: pass
    note: "ledger-delivery.exit0;OPEN3/DRIFT0/REGRESSION0/ok219, recorded in AGENTS.md. Additional inherited-const LLVM probe supplements the unchanged original frozen-C A08-07 probe. Final missing-directory package-path follow-up needs a rebuilt final compiler/probe replay."
  - cmd: "tn test tests (fresh target/editor-remaining/debug/tn.exe)"
    result: pass
    note: "corpus-delivery.exit0;2357 passed/0 failed. This compiler predates the final untitled package-path ownership fix and requires rebuild/replay before final delivery."
  - cmd: "npm test (bounded process-inspection replay)"
    result: pass
    note: "extension-delivery-replay.exit0;103/103,0 skipped on frozencompiler aae57405. An unbounded test-only CIM subprocess caused the earlier101/102 failure; probes now have a deadline and a stalled-subprocess regression. Real supervisor/descendant termination and unrelated-survivor assertions remain."
  - cmd: "cargo nextest run --workspace --no-fail-fast; cargo test --manifest-path tools/Cargo.toml --workspace"
    result: fail
    note: "Both delivery attempts stopped during compilation when C: reached0 free bytes (LNK1318/filesystem,os112). No test pass inferred. Verified no live Cargo/rustc/link processes, removed only private target incremental caches with resolved workspace containment checks;16GB recovered. Root nextest replay is active; tools replay follows."
  - cmd: "Final frozen LSP composition: focused tests, executable probes and actual Extension Hosts"
    result: pass
    note: "Server SHA2563dc01d1f; focused23/23, client19/19, boundary7, remote rename3/local controls2 and authoritative ranged-buffer probes pass. Actual VS Code1.147 remote rename4/4 (run-mnZrqA) and generated navigation9/9 (run-MzfmKb) use the same frozen server. Evidence: target/editor-generated/integration.md and delivery.yaml."
  - cmd: "cargo test --manifest-path tools/Cargo.toml --workspace (delivery integration)"
    result: fail
    note: "Remote/protocol integration passed through session tests; session42/43, an_untitled_input_analyzes_from_the_overlay fails renaming a local with OutsideRootPackage. tools-delivery.exit101. This is a remaining integration defect, not a passing delivery."
  - cmd: "cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: pass
    note: "check-final.exit0 and clippy-final.exit0; 3882 source/fixture/configuration hashes match integration-source.json at subsequent inspection. Sandbox incremental hard-link fallback warnings are recorded. Later fixes require renewed checks of affected scope."
  - cmd: "cargo test -p analysis --test file_ops"
    result: pass
    note: "2/2 at initial folder implementation; first folder regression failed with an empty RenamePlan."
  - cmd: "cargo test -p analysis --test overlay_imports"
    result: pass
    note: "2/2; initial virtual sibling regression reproduced E4301."
  - cmd: "cargo test --manifest-path tools/Cargo.toml -p typednative-lsp --test remote_workspace"
    result: pass
    note: "2/2, actual exit0 in target/editor-remaining/remote-tests.exit."
  - cmd: "cargo test --manifest-path tools/Cargo.toml -p typednative-lsp --lib remote::tests"
    result: pass
    note: "4/4; target/editor-remaining/remote-boundary-tests.exit0. Includes exact-root/contained directories, provider path relationships and refusal of generated read-only roots."
  - cmd: "npm run compile; node --test out/test/remoteWorkspace.test.js out/test/remoteFiles.test.js"
    result: pass
    note: "24/24; remote-watch-tests.exit0. Empty-directory watcher regression first failed because the glob excluded directories; create/delete now rescans complete catalogues."
  - cmd: "WSL tn-linux portable GDB --batch worker -x worker.gdb (independent parent replay)"
    result: pass
    note: "posix-worker-replay.exit0; native thread2 stops at worker.tn:3, index2/observed77, thread1 also visible, normal process exit. Parent checked actual transcript, not only agent report."
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "Self-test passes;1070 asserted/74 check-only/0 pending; banners/index/roadmap agree. Final integrated delivery still pending."
  - cmd: "Fresh copied LSP7a5dad + actual VS Code remote-index host"
    result: fail
    note: "run-jn98nV: no provider directory reads or workspace-folder notification before unopened-import timeout, despite document open and successful server startup. Added actual folder-event telemetry/wait to diagnose; this replay does not prove remote integration."
  - cmd: "Actual VS Code remote-index host launched in a saved fixture.code-workspace"
    result: pass
    note: "run-AO3uP0; remote-host-final.exit0;5/5 checks. Real provider enumeration/unopened nested import, changed type diagnostics, correction clears diagnostics, deletion invalidation and actual add/remove root events. Prior failures came from the single-folder window's uncompleted conversion to another workspace; retained as RED evidence. Server copied SHA2567a5dad... prevents rebuild locks; final whole-snapshot gates remain."
  - cmd: "npm test (extension integration preflight)"
    result: pass
    note: "97 passed/0 failed/0 skipped; extension-preflight.exit0. Snapshot-specific; Test Explorer implementation and later fixes still need final acceptance."
  - cmd: "python target/editor-debug/audit-perf-guard.py"
    result: pass
    note: "Independent parent replay:258 frozen source inputs,3 controlled compilers,4 O0/O2 GC/no-GC modes,108 native executions reconciled; non-debug IR and object.text identical. Actual exit0; no timing claim."
  - cmd: "python target/editor-debug/linux/portable/audit-integrity.py"
    result: pass
    note: "Independent parent replay:26 packages/13,882,798 bytes, exact hashes/embedded control metadata, zero unresolved libraries, no system installation; posix-integrity-audit.exit0."
  - cmd: "cargo check --workspace --all-targets (integration preflight)"
    result: pass
    note: "check-preflight.exit0;63s, jobs1, private parent target. Later inner-helper/coverage fixes still require final gates."
  - cmd: "cargo fmt --all -- --check"
    result: pass
    note: "fmt-integration.exit0 after TestOutput formatting repair. No whole-workspace formatting write."
  - cmd: "python target/editor-remote-packages/boundary-review-regressions.py --binary target/editor-generated/typednative-lsp-delivery.exe"
    result: pass
    note: "Independent parent replay7/7; remote-boundary-final.exit0, serverSHA256786fbf34. Includes original four failures plus directory-only metadata, dirty root lifecycle and8 transactional invalid-snapshot cases."
  - cmd: "Actual remote Extension Host with frozen server786fbf34"
    result: pass
    note: "run-gHwvBs5/5; remote-host-boundary-final.exit0, VSCode1.147.0; actualadd/removefolder events observed. Final client/compiler/tools gates remain."
  - cmd: "Actual local generated Extension Host through tracked scripts/test-host.mjs"
    result: pass
    note: "Independent parent replay9/9 run-76hUhz; generated-host-final.exit0, server786fbf34. Script now prepares package/src/main/header fixtures before launch; no ignored custom fixture preparation needed. Includes generated+stdlib definition/content/reference/call-hierarchy, stale content, untitled rename and restart."
  - cmd: "cargo test --manifest-path tools/Cargo.toml --workspace (first integration)"
    result: fail
    note: "Lib18/19: old remote-overlay unit fixture omitted registered State.roots, so new ownership filter correctly masked all baseline entries. Added its actual three roots; assertions unchanged. Full replay now running in tools-integration-final.log."
  - cmd: "cargo test --manifest-path tools/Cargo.toml --workspace (second integration)"
    result: fail
    note: "Lib19/main2/corpus1/refresh3/generated4/cancel1/options3 pass. Protocol55/56: hierarchy follow-up after remove/re-add returnsBtarget instead ofCtarget. Investigating preserved clean/dirty buffer ownership versus disk replacement; no assertion weakened. tools-integration-final.exit101."
  - cmd: "python target/editor-diagnostics/cancel-overhead-final/measure.py --quiet-window-confirmed"
    result: pass
    note: "Parent executed once after both active agents explicitly acknowledged no live commands/build barrier and process inventory was empty. Exit0;96 samples/6 warmups/12 matching functional checks on controlled316-site ON/OFF release binaries. Paired wall changes+0.061/+0.435/-5.785%, mixed directions and intervals spanning zero; no speedup, zero-cost or universal overhead claim. RESULTS.md retains unfavorable samples and CPU timer quantization."
  - cmd: "cargo test --manifest-path tools/Cargo.toml -p typednative-lsp"
    result: fail
    note: "Initial sandbox run: protocol44/56; 11 URI/path-casing failures plus a remote-close compatibility regression. Fixed the compatibility check; local-scratch replay pending. No blanket passing claim."
  - cmd: "cargo build -p driver -p codegen-c"
    result: pass
    note: "Actual exit0 in target/editor-remaining/build.exit; subsequent changes require final gates."
  - cmd: "python scripts/reverify_gaps.py --tn target/debug/tn.exe"
    result: pass
    note: "Actual exit0, OPEN3/DRIFT0/REGRESSION0/ok218; audit exit0, 61 phases/762 gaps/159 high/194 RC. AGENTS record updated for compiler snapshot on15d56861; later edits need another final run."
metrics_exceeded:
  - rule_id: ENG-3.4
    value: "Remote snapshot and file-move handlers exceed the approximate 50-80 line guideline."
    justification: "Validation and coherent multi-map/generation updates form one transaction under one state lock; review at integration."
open_risks:
  - "The full workspace2621/corpus2357/frozen ledger219 evidence precedes later unrelated runtime/stdlib/network changes. Current affected editor/native acceptance passes, but no whole-workspace certification of that concurrent work is claimed."
  - "CodeLLDB1.12.3 on Windows can repeatedly stop on non-continuable fast-fail after an expected abort. Source inspection works; natural completion of that session is unverified. Cancellation is skipped, never fabricated success."
  - "Coverage measures emitted executable lines, not branches. Native execution requires saved sources accessible to the extension host; virtual filesystem execution needs a provider. Retained directory artifacts remain outside the single-file compiler contract."
  - "Inner checkpoints bound visits, not milliseconds. Controlled96-sample overhead evidence has mixed directions and uncertain intervals; there is no negligible-cost or speedup claim."
  - "Generated/stdlib navigation is read-only. A worker queries its initiating input graph; unrelated unreachable open files are not simultaneously queryable through that compilation. Remote snapshots do not execute build actions or fall back to unavailable host inputs."
  - "Existing associated const-generic/parser boundaries, unsupported debug families and optimized-away variables remain documented. No language behavior is invented by editor queries. No commit or publication was performed."

```

The pre-checkpoint local compiler was retained at `target/editor-remaining/tn-before.exe`
(SHA256 `6b2a29aa5bc37a7a14bf7c9d150a275e13657c84434ff80ab1fb55799991ce4e`).
It is an existing local binary, not proof of a clean source baseline. The observed repository HEAD
when it was retained was `15d56861`; earlier editor changes remain uncommitted.
