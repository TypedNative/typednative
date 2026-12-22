# Remaining editor and language parity implementation plan

**Goal:** Complete all eight user-requested editor/compiler tooling groups, with direct evidence for every requested behavior.

**Architecture:** Reuse checker-owned applicability and type facts in semantic queries. Keep filesystem access in the VS Code client for non-file workspaces; transport project snapshots to the server. Reuse native debugger engines and compiler instrumentation rather than inventing editor-only language semantics.

**Spec:** Phase 56, applicable language phases, `docs/DESIGN.md` and `docs/ENGINEERING.md`. Preserve the existing uncommitted editor changes. No commit or publication is authorized.

## Delivery requirements

- [x] Completion: specialized extension receivers, block generics, `where`, direct-import `implements` visibility, instantiated method details, enum extensions, metadata descriptor/set members. Positive and negative cases must agree with the checker.
- [x] Remote workspace: enumerate client filesystem sources and manifests, resolve sibling imports, preserve original URIs, handle edits/deletes/root removal without writing remote documents to local disk.
- [x] File operations: folder/file moves, component-aware import edits, `didRenameFiles`, overlay remapping and automatic coherent reanalysis. Exercise multi-root batches and stale generations.
- [x] Test Explorer: debug profiles, continuous runs, real execution coverage and persistent invalidated discovery index. Do not report synthetic coverage as measured execution.
- [x] Native debugging: aggregate/string values, lexical scopes, optimized builds, POSIX/DWARF, threads, and real VS Code native session validation. Platform availability limits are evidence gaps, not successful delivery.
- [x] Cancellation: checkpoints inside large HIR/MIR items and passes; no partial-result/cache publication, no cross-project cancellation.
- [x] Diagnostics/actions: audit all emitted diagnostic codes against explanations; add missing substantive explanations and extension-method visibility fixes, with declaration/overload correctness and all-or-nothing edits.
- [x] Generated/synthetic navigation: expose read-only virtual sources and correct URI/span mapping in definition, declaration, references and hierarchy, while preserving edit restrictions.

## Execution and evidence

Each group follows regression test -> failing run -> implementation -> targeted passing run -> review. Update normative rules through CHANGELOG before implementation and keep the phase banner/index/roadmap synchronized. Do not label planned rules as delivered.

Run relevant focused Rust/TypeScript/protocol/Extension Host tests during work. At delivery run applicable ENG-5 workspace/tools gates, compiler corpus, status checks and gap probes; record exact results under `docs/status/`. Maintain this full checklist across turns; a partial milestone does not complete the goal.

## Review focus

- Exact receiver/constraint/import applicability rather than matching a nominal name alone.
- Filesystem boundaries, URI identity and path-prefix collisions.
- Cancellation and generation invalidation during scans and moved open buffers.
- Debug/coverage results must come from actual compiler/runtime/debugger execution.
- Generated documents remain readable but cannot be rewritten by rename or quick fixes.

## Integration ledger (not completion claims)

- Completion:27 focused parity tests and8 native O0/O2 GC/no-GC executions passed; canonical enum dispatch and associated receiver constraints repaired. Delivery: `target/editor-completion/completion-delivery.yaml`. Integrated gates/review remain.
- Remote: overlay-only imports and snapshot protocol/lifecycle tests pass; real FileSystemProvider smoke exposed that findFiles can hang without a search provider. Replaced it with provider readDirectory enumeration;24 client tests pass, including create/delete of empty namespace directories. Real host5/5 now proves unopened imported definitions, type updates, correction clearing diagnostics, deletion and actual add/remove root events (run-AO3uP0; saved workspace avoids whole-window conversion). Snapshot package reader passes16 remote-package tests; canonical alias-source identity passes137 resolver tests. Independent executable boundary review exposed four remaining integration defects: host fallback before snapshot1, stale dependent workers, parent catalogues resurrecting child-owned sources, and provider-tree inference from user directory names. Fixes/replays remain required.
- File operations: nested folder imports, two-project batches, moved unsaved buffers and post-move definition locations pass targeted tests. Independent review found physical-root guessing and shared replacement text corrupt imports through namespace aliases; canonical root relocation/per-import alias preservation and provenance-aware edit refusal now pass7 focused tests (alias-relocation-delivery.yaml). Integrated tools gates remain.
- Test Explorer: persistent index/continuous Run are wired and20 focused tests pass. Native retained executables, strict Debug and measured executable-line Coverage are being implemented under Phase32rev15/44rev38/08rev20/56rev81. Official API/types floor1.88 is installed/pinned; no coverage cast against1.85 types.
- Debugger: current metadata already covered more aggregate families than old editor status prose claimed. Phase08rev20 reconciles that prose and requires real addressed-value/packed-layout/optimized-wrapper evidence. Real native RED tests exposed optimized user-main instructions inlined into an undescribed synthetic wrapper; artificial line-zero anchoring is specified. Windows native17 tests and actual CodeLLDB host5 checks pass; real POSIX engine variable/stepping/thread evidence remains required. Linked Linux execution/DWARF verification alone does not prove native debugger inspection.
- Cancellation: sampled inner checkpoints and cache recovery tests pass. Review found queued tokens can hide an older running token at shutdown; explicit owner-local stop and active-generation cancellation now pass5 deterministic worker tests. Backend progress-owner stdio regression passes. Additional review found unpolled NativeCalls, HIR recursive local collection, owner-return call graph and MIR parameter metadata walks; focused fixes and a refreshed attributable overhead experiment are required.
- Diagnostics:354 explicit audited explanations (296 additions), forwarded/formatted code families and8 E4305 direct-import action tests pass focused checks. No generic fallback; final integrated review/gates remain.
- Generated navigation: source-map APIs and two protocol flows pass. Project/generation ownership, real content/query behavior, mutation refusal and live host integration remain under integration review.

Initial broad tools replay with default sandbox temp had11 URI casing failures and one real remote-close regression. Repo-local scratch removed those path failures; the next protocol snapshot passed53/56, exposing two new scoped-URI expectation updates and the remote legacy save/close case. Subsequent fixes and standard diagnostic-refresh support require a fresh complete tools run. Do not erase these initial failures or claim an integrated pass from focused tests.

Probe snapshot: driver/frozen-C build exit0; ledger OPEN3/DRIFT0/REGRESSION0/ok218; audit61/762/159/194 exit0; AGENTS recorded. Later compiler/runtime changes need final probes again. No commit/push/publication.

Final acceptance: [editor-remaining-delivery.md](../../status/editor-remaining-delivery.md). All eight groups verified; broader phase limits and concurrent-source snapshot boundaries remain explicit. No commit/publication.
