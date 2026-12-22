# Editor follow-up implementation plan

**Goal:** Recognize grouped tests, isolate cancellation by project/generation and validate the actual VS Code extension in an Extension Host.

**Spec:** Phase56 rev80, Phase32 grouped attributes and `docs/ENGINEERING.md`. Preserve previous uncommitted rev79 work. Do not commit or publish.

- [x] Add RED/GREEN grouped-attribute discovery regressions and fix the lexical reader without new dependencies.
- [x] Reproduce cross-project cancellation/reset interference; add generation tokens and a scoped compiler polling context, route progress cancellation only to its owner, and cover stale/superseded generations and prevent cancelled parses from poisoning the cache.
- [x] Add and run a real isolated Extension Host smoke against the actual built LSP, preserving user settings and extensions.
- [x] Run relevant analysis/LSP/extension/compiler gates without competing rebuilds of running test binaries; reverify gaps and record actual results, limitations and synchronized status.
