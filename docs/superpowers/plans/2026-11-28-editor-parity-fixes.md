# Editor parity fixes implementation plan

**Goal:** Correct the editor defects reproduced in the VS Code/LSP review without changing language semantics.

**Architecture:** Keep semantic queries in `crates/analysis`, protocol routing and encoding in `tools/lsp`, and editor integration in `editors/vscode`. Reuse existing test harnesses and dependencies.

**Spec:** `docs/plans/phase-56-editor-tooling.md` revision 78; `docs/ENGINEERING.md`.

- [x] Add failing protocol regressions for semantic token delta reconstruction and hierarchy isolation across projects and generations. Fix encoding and route follow-up hierarchy requests to their originating project/generation.
- [x] Add analysis regressions and correct source-aware hover/member queries, fallback signature help and grouped attribute hover where possible without parser changes.
- [x] Correct VS Code document selection, relative debug source paths, lexical test discovery, fallback grammar, watcher disposal and settings/documentation parity, with focused regressions.
- [x] Run analysis and LSP suites, extension tests, applicable compiler gates, gap re-verification/status checks; record actual results and limitations. Do not commit.

Existing contracts remain authoritative. No phase status classification or normative language rule changes are planned.
