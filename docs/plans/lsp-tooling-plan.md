# LSP and Editor Tooling â€” Feature Plan

> **Status:** Feature Plan draft, 2026-11-21, **not normative**.
> **Design:** [`docs/design/lsp-tooling.md`](../design/lsp-tooling.md), draft, 2026-11-21.
> **Readiness:** **READY/DELIVERED** â€” F0a, F0b, F1, F2 and F3 are landed (Phase 56 rev 4); the remaining items are the deferrals recorded in Phase 56 Section 11.
> **Purpose:** map the tooling contract to prospective rules, diagnostics, interactions and conformance cases. It is not a language Specification and it does not override any frozen phase.

## 1. Scope, non-goals, dependencies, terminology

### 1.1 Scope

- A compiler-side analysis API (`crates/analysis`) that exposes a `Project`/`Compilation` model, an overlay for unsaved `.tn` buffers, staged diagnostics and editor queries.
- A separate LSP server (`tools/lsp`) and a VS Code client (`editors/vscode`).
- v1: diagnostics, hover, goto-definition and rename of locals/parameters.
- Later: completion, document symbols, semantic tokens, inlay hints, code actions, field/type/import and cross-module rename.
- The span contract that makes goto/hover/rename exact (`ExprKind::Field`, `TypeSegment`, `Def`, `ImportBinding`).

### 1.2 Non-goals

- No language-semantics change.
- No source-level DAP/debugger, pretty-printer, REPL or playground. Those are separate designs; they
  may reuse `crates/analysis`. A launch-only configuration (rev 59) builds with `tn` and runs the
  executable without breakpoint semantics.
- No codegen/link diagnostics in the editor; no clang or build-action execution.
- No CI pipeline (Phase 00 rev 4).
- No package-manager support in v1; untitled buffers (rev 53) and simultaneous multi-root analysis (rev 54) landed.
- No external dependency in the compiler workspace.

### 1.3 Dependencies

| Dependency | Role |
|---|---|
| Phase 29 rev 6 | Existing LSP scope; Deferred. Revived in staged form by this feature. |
| Phase 01 | AST nodes and spans; `ExprKind::Field`, `TypeSegment`. |
| Phase 02 | `Def`/`DefTable`/`Resolution`; `name_span` addition. |
| Phase 43 | `ImportBinding`; alias and path-segment spans. |
| Phase 44 | `build.tn`, `BuildGraph`, namespace roots and `GenerationState`. |
| Phase 49C | `import c` generation, `ffi-c`, action cache. |
| Phase 50 | Standard library sources; diagnostic parity includes them. |
| Phase 00 rev 4 | No CI; manual gates. |

### 1.4 Terminology

Project, Compilation, frontend stage, semantic stage, overlay, use index, name span, v1. See Design Â§3.

## 2. Imported Design decisions

| ID | Decision | Status |
|---|---|---|
| D1 | LSP first; DAP/REPL later | accepted |
| D2 | `crates/analysis`, `tools/lsp`, `editors/vscode`; `tools/` excluded from root workspace, own lockfile | accepted |
| D3 | Analysis through MIR/analyses; no codegen/link/driver | accepted |
| D4 | Staged `analyze_frontend`/`analyze_semantics`; cancellation | accepted |
| D5 | Overlay for `.tn`; manifest/`build.tn` from disk in v1 | accepted |
| D6 | `import c` mirrors `tn check`, in-process, cached, no subprocess | accepted |
| D7 | `name_span` and `UseIndex` before queries; no textual rename | accepted |
| D8 | Rename staged: locals/params first; refuse unsupported categories | accepted |
| D9 | v1 features: diagnostics, hover, goto, rename locals/params | accepted |
| D10 | Worker thread owns `Project`; fresh `Compilation`; panic recovery | accepted |
| D11 | LSP over stdio; UTF-16; full sync v1; file URIs only | accepted |
| D12 | Characterization vs `tn check`, including overlay; protocol tests; manual gates | accepted |
| D13 | No CI; manual gates | accepted |

## 3. Decision Matrix

| ID | Question / decision | State | Source | Affected rules | Reason |
|---|---|---|---|---|---|
| T1 | First deliverable is LSP, not DAP/REPL | `CLOSED` | D1 | Protocol scope | Immediate editor value; DAP/REPL need separate execution models. |
| T2 | Server/client placement | `CLOSED` | D2 | Repository/build boundary | Keeps compiler zero-dep and the server close to the API. |
| T3 | Analysis includes MIR/analyses, excludes codegen/link | `CLOSED` | D3 | Diagnostic parity, API | Ownership/move diagnostics are the interesting ones; codegen/link needs clang. |
| T4 | Two analysis stages with cancellation | `CLOSED` | D4 | Latency, publication order | Full analysis at 10k lines is ~480 ms lower bound. |
| T5 | Overlay scope and precedence | `CONSTRAINED` | D5 | Overlay contract | `.tn` only; manifest/`build.tn` disk; paths canonicalized. |
| T6 | `import c` uses the `tn check` path | `CLOSED` | D6 | FFI parity | In-process `ffi-c`; cache; no subprocess; generated artifacts only. |
| T7 | `name_span` representation | `CLOSED` | D7 | Phase 01/02 AST contract | Decided in F0a: a field on `Def`, equal to `span` for synthesized prelude definitions. |
| T8 | `UseIndex` required; no text search | `CLOSED` | D7/D8 | Rename, references | Text search edits comments/strings and misses shadowing. |
| T9 | v1 rename categories | `CONSTRAINED` | D8 | Rename contract | Locals/params and declarations with exact spans; categories without exact spans refused. |
| T10 | v1 feature set | `CLOSED` | D9 | Protocol surface | Keeps the first release small. |
| T11 | Worker/panic model | `CLOSED` | D10 | Concurrency, recovery | `Symbol` is `!Send`; fresh `Compilation` makes panic recovery tractable. |
| T12 | Position/sync model | `CLOSED` | D11 | Protocol | UTF-16 is LSP default; full sync is simpler and correct. |
| T13 | Diagnostic parity scope | `CONSTRAINED` | D12/D3 | Diagnostics | Front-end + MIR/analyses match `tn check`; codegen/link-only diagnostics excluded and documented. |
| T14 | Tool dependency versions | `INTERNAL` | D2 | Build | Exact pins in `tools/`; no observable behavior. |
| T15 | Latency targets | `CONSTRAINED` | D4 | Performance gate | F0b measured 77 ms front end / 202 ms full at 12,001 lines / 2,000 functions (release, simple bodies); targets remain goals, not guarantees; a real-code benchmark is required. |
| T16 | CI | `CLOSED` | D13 | Gates | No CI; manual gates per Phase 00 rev 4. |
| T17 | Completion, document symbols, semantic tokens, inlay hints, code actions | `DEFERRED` | D9 | Later protocol | Not needed for v1; no current acceptance/rejection rule. |
| T18 | Field/type/import and cross-module rename | `DEFERRED` | D8 | Later rename | Requires span work and multi-file edits. |
| T19 | Source-level DAP/debugger, pretty-printer, REPL/playground | `DEFERRED` | D1 | Out of scope | Separate designs. Rev 59 adds only a launch configuration (build with `tn`, run the executable, no breakpoints). |
| T20 | Hover docs, untitled buffers, multi-root, incremental sync | `CLOSED` | D9/D11 | Later protocol | All four landed (revs 14, 53, 23 and 37); no current boundary remains. |
| T21 | Stdlib parse/check cache | `PARTIAL` | D4 | Performance | Rev 60 caches the parsed AST of every source, including the standard library, across generations. The type check still reruns over the whole crate; the check half remains open. |
| T22 | Phase 29 revision / tooling Specification | `CLOSED` | D1/D9 | F1 acceptance | Owner: editor tooling. Closure: Phase 29 rev 7 supersedes its LSP Â§5.2 with **Phase 56 rev 1**, which adopts the v1 editor contract (2026-11-21). |

## 4. Rule inventory

### 4.1 Tooling contract (prospective)

- **T4.1.1** The analysis API MUST expose the frontend stage independently from the semantic stage.
- **T4.1.2** The LSP MUST publish frontend diagnostics before the semantic stage completes, and MUST NOT block them on that stage.
- **T4.1.3** A newer edit MUST invalidate prior results; stale diagnostics/queries MUST NOT be published.
- **T4.1.4** The overlay text MUST take precedence over disk for analysis; `didClose` MUST fall back to disk.
- **T4.1.5** `package.tn.json` and `build.tn` MUST be read from disk in v1; a saved change triggers reanalysis.
- **T4.1.6** Positions MUST be UTF-16 code units; byte spans are converted using the `SourceMap` line table.
- **T4.1.7** v1 supports `file:` URIs and `untitled:` buffers (rev 53); remote editing is outside the contract.
- **T4.1.8** A worker thread owns `Project`; no compiler `Rc`/`Symbol` crosses a thread.
- **T4.1.9** A panic in analysis MUST NOT terminate the server; the next analysis MUST work from the persistent `Project` state.
- **T4.1.10** The server MUST NOT write user sources; `import c` cache/generated artifacts are allowed.

### 4.2 Span contract (Phase 01/02/43)

- **T4.2.1** `ExprKind::Field` MUST carry the span of the field identifier, not only the whole projection.
- **T4.2.2** `TypeSegment` MUST carry the span of its identifier.
- **T4.2.3** `Def` (or the definition table) MUST provide the span of the declared name, distinct from the declaration span.
- **T4.2.4** `ImportBinding` MUST provide the local-alias span and the path-segment spans.
- **T4.2.5** Existing `Def.span`/`Expr::span` meanings remain; the new spans are additive.
- **T4.2.6** Pretty-printing and existing diagnostics MUST remain unchanged (round-trip tests).

### 4.3 Rename contract

- **T4.3.1** Rename MUST use `UseIndex` keyed by `DefId`; textual search is forbidden.
- **T4.3.2** v1 rename covers locals and parameters; F3 extends it to fields, types, variants, free
  functions, consts, globals, generic parameters, local statics and import aliases, and to the
  declarations whose `name_span` is exact.
- **T4.3.3** A category without an exact name/use span MUST be refused with a request error. F3
  refuses methods, type aliases, overload groups/members, predicates, build inputs, builtins,
  `extern(...)` functions and the root `main`.
- **T4.3.4** A rename edit is all-or-nothing; no partial workspace edit.
- **T4.3.5** Renaming a stdlib/external/generated symbol is refused; F3 limits every edit to the
  root package and to real source files.
- **T4.3.6** Shadowing is resolved by `DefId`, not by spelling.
- **T4.3.7** F3 rename edits the import path segments that name a renamed declaration, leaves an
  explicit alias and its `via_alias` uses untouched, and renames an alias only with the uses bound
  through it.
- **T4.3.8** A rename with any use or path edit outside the root package is refused.
- **T4.3.9** `prepareRename` is advertised (rev 5): it returns the exact identifier range and current
  text, `null` where no declaration or import alias is named, and the same refusal message as
  `rename` otherwise; `rename` remains authoritative.

### 4.4 FFI/C import contract

- **T4.4.1** `import c` MUST use `build::cimport::generate_with_cache` as `tn check` does.
- **T4.4.2** The generator MUST run in-process; no clang/libclang/subprocess.
- **T4.4.3** The cache key MUST include target, defines, include roots, language mode, tool identity, primary header and observed includes.
- **T4.4.4** `prune` MUST be false in the LSP.
- **T4.4.5** A missing/invalid header MUST produce the same diagnostic as `tn check`, not a server error.
- **T4.4.6** Generated artifacts MUST be compiler cache, never user source.

### 4.5 Language-semantic inventory

This feature defines no new language rule. The following rows are **Not applicable** except the span fields:

| Area | Status | Reason |
|---|---|---|
| Syntax and ambiguity | **Applicable (additive spans)** | T4.2.1-T4.2.4; no grammar change. |
| Name lookup | **Not applicable** | Existing `Resolution` maps are reused; `UseIndex` is derived, not a new lookup rule. |
| Types, inference, conversions, generics, constraints | **Not applicable** | No change. |
| Ownership and lifetime | **Not applicable** | No change; `analysis` runs the existing analyses. |
| Evaluation order and effects | **Not applicable** | No language change; analysis order is a tooling choice. |
| Initialization and destruction | **Not applicable** | No change. |
| Compile-time and runtime behavior | **Not applicable** | No change. |
| ABI and FFI | **Not applicable** | No ABI change; `import c` reuses the Phase 49C path. |
| Tooling protocol | **Applicable** | T4.1, T4.3, T4.4. |

### 4.6 Code action contract

- **T4.6.1** The server advertises `codeActionProvider` with `QuickFix` and no resolve.
- **T4.6.2** Actions are derived from the server's own diagnostics for the request's file and
  generation; the client's `context.diagnostics` is not trusted.
- **T4.6.3** F3 defines six single-file fixes: import a missing name and qualify it with an
  already-imported module (E0201), add the `write` mark (W1101), remove the leading dot of a
  compiler-known optional/Result pattern (E4614), discard a `Result` explicitly (W0302), and replace
  an unknown attribute with the compiler's suggestion (W3201).
- **T4.6.4** A code action never edits another file; cross-file edits remain rename-only.
- **T4.6.5** Ambiguous import/qualify candidates give one action per module and none is preferred;
  a stale generation returns no actions.
- **T4.6.6** No diagnostic code or schema changes; W3201's replacement is the compiler's existing
  unique suggestion.

## 5. Invalid cases and diagnostics

| Condition | Stage | Result |
|---|---|---|
| Invalid JSON-RPC/LSP params | LSP | `InvalidParams`; no analysis. |
| Unknown file/URI outside the workspace | LSP | Empty/null result; no crash. |
| `untitled:` URI | LSP | Analyze the overlay as a virtual synthetic package; results carry the original URI (rev 53). |
| Stale generation response | LSP | Discarded; not published. |
| Rename of a category without exact span | LSP rename | Request error naming the category. |
| Rename of stdlib/external/generated symbol | LSP rename | Request error. |
| Rename with a non-exact use or an invalid target | LSP rename | Request error; no partial edit. |
| Rename outside the root package | LSP rename | Request error; no edit. |
| prepareRename with no declaration/alias | LSP | `null`; no error. |
| prepareRename on a refused category | LSP | Same `InvalidRequest` message as `rename`. |
| Code action on a stale generation | LSP | No actions; the next generation recomputes. |
| Ambiguous import/qualify candidate | LSP | One action per candidate; none preferred. |
| Code action with no applicable edit | LSP | No action (not a disabled action). |
| Analysis panic | Worker | Internal diagnostic; server continues; next analysis must be correct. |
| Missing/invalid C header | `import c` | Ordinary compiler diagnostic, same as `tn check`. |
| C namespace cache stale/absent | `import c` | Regenerated in-process or diagnosed; no subprocess. |
| Manifest/`build.tn` changed but unsaved | Analysis | Disk version used; save required (v1). |
| Position inside a comment/string | Query | No node; empty/null result. |
| Byte offset not on a char boundary | Query | Empty/null result; no panic. |

Compiler diagnostics keep their existing codes, spans and wording. The LSP does not invent language diagnostics.

## 6. Cross-feature compatibility

| Feature | Prior rule | Action | Owner |
|---|---|---|---|
| Phase 29 LSP | Diagnostics/hover/goto/completion/inlay over stdio; `tower-lsp`; Deferred | Revive the v1 subset; completion/inlay in F2; broad rename and quick fixes in F3; no optimizations | Phase 56 (supersedes Â§5.2) |
| Phase 01 AST | Every node has `NodeId`/`Span`; `ExprKind::Field`, `TypeSegment` | Add field-name, segment and rev-25 member spans; no grammar change | Phase 01 |
| Phase 02 `Def`/`Resolution` | `Def.span` is the declaration span; `Resolution::field_def` was declared but never filled; no inverse index | Add `Def.name_span`; record `Resolution::uses` and `UseSite.via_alias`; field accesses come from `CheckResult`; derive `UseIndex`; no lookup change | Phase 02 |
| Phase 43 imports | `ImportBinding` has the import span | Add alias/path-segment spans; F3 edits the path segment; no visibility change | Phase 43 |
| Phase 44 build | `build.tn`/`BuildGraph`/`GenerationState` | Read from disk; reuse generation state; no action execution | Phase 44 |
| Phase 49C `import c` | In-process `ffi-c`, `ActionKey` cache, transactional generation | Reuse exactly; `prune=false` | Phase 49C |
| Phase 50 stdlib | Library sources and diagnostics | Include in parity; no change | Phase 50 |
| Phase 00 CI | CI postponed | Manual gates only | Phase 00 |
| `symbol` | `Rc<str>`, `!Send`; interning deferred | Worker thread; no parallel compiler state | `symbol` |

Migration: none for user programs. AST/`Def`/`ImportBinding` span fields are additive; existing consumers keep their spans.

## 7. Semantic invariants and implementation freedom

### Invariants

- **I1** For the same sources and options, `analysis` reports the same front-end/MIR diagnostics as `tn check`, excluding documented codegen/link-only diagnostics.
- **I2** Overlay text is authoritative; same-text-as-disk is indistinguishable from disk; different text wins.
- **I3** v1 rename edits every and only the uses resolved to the same `DefId`; unsupported categories are refused, never text-searched.
- **I4** A stale analysis result is never published after a newer edit.
- **I5** The server does not write user sources; compiler cache/generated artifacts are the only writes.
- **I6** A panic does not corrupt the persistent `Project`; the next analysis is valid.
- **I7** `name_span` is exact for every category the LSP claims to support.

### Implementation freedom

- `tower-lsp-server`/`tokio` versions and transport details (within LSP over stdio).
- `UseIndex` data structure and build algorithm.
- Full vs incremental document sync (v1 full).
- Parse/AST/stdlib cache, worker/channel shape, extension packaging.
- Exact hover text beyond type/declaration in v1.

## 8. Cases and counterexamples

### Accepted cases

- Open a package; `didChange` with different text; frontend diagnostics match the overlay, not disk.
- Open a single `.tn` file; analysis uses the synthetic package.
- Rename a local/parameter with shadowing; declaration and all same-`DefId` uses change.
- Hover/goto on a local/parameter/declaration with an exact name span.
- FFI package with a current generated namespace; diagnostics match `tn check`.
- `didSave` with text equal to disk removes the overlay; `didClose` reanalyzes from disk.
- Injected panic; next analysis works.

### Rejected cases

- Rename a field/type/import before its span lands: request error naming the category.
- Rename a stdlib/external symbol: request error.
- Textual-search rename: forbidden by contract.
- `untitled:` buffer: analyzed from the overlay as a virtual project (rev 53); imports resolve only from its synthetic root.
- Stale response after a newer edit: discarded.
- Analysis panic that kills the server: forbidden.

### Boundary cases

- UTF-16 surrogate pairs in identifiers/comments; CRLF; empty file; position at EOF.
- Two modules importing the same name with aliases; shadowing in nested blocks.
- FFI with a missing header, stale cache, and current cache.
- `didChange` without save; `didSave` with different text; `didClose` before/after save.
- Unsaved `build.tn`/manifest (disk used).
- Rename at a declaration vs a use vs a comment/string (comment/string has no def).
- Analysis on a file outside any package; file with only imports; file with no `main`.

### Counterexamples considered

- **Textual rename** would edit comments/strings and miss shadowing; rejected by I3/T4.3.1.
- **Full analysis before frontend diagnostics** would delay the editor by ~480 ms at 10k lines; rejected by T4.
- **`Def.span` as the rename/goto span** would select the whole declaration; rejected by T4.2.3.
- **`import c` via clang** was the initial assumption; the codebase uses in-process `ffi-c` (Design Â§4.3), so the subprocess design is rejected.
- **Treating `Symbol` as `Send`** would require an interning/`Arc` change; rejected for v1 in favor of a worker thread.

## 9. Traceability and readiness

### Traceability

| Design | Plan requirement | Prospective rule/contract | Conformance |
|---|---|---|---|
| D1/D9 | v1 feature set | T4.1, Â§4.3 | LSP protocol tests |
| D2 | placement/build | T2/T14 | manual tools build |
| D3 | analysis scope | T3 | corpus characterization |
| D4 | staged analysis | T4.1 | latency + cancellation tests |
| D5 | overlay | T4.1.4/T4.1.5 | overlay tests |
| D6 | FFI | T4.4 | FFI parity tests |
| D7 | spans/use index | T4.2/T4.3 | parser/Def/import span tests |
| D8 | rename staging | T4.3 | rename tests/refusals |
| D10 | worker/panic | T4.1.8/T4.1.9 | panic recovery test |
| D11 | positions/sync | T4.1.6/T4.1.7 | UTF-16/CRLF tests |
| D12 | tests/gates | Â§5/Â§8 | manual gate record |
| D13 | no CI | T16 | gate record only |

### Delivery boundaries

- **F0a (landed 2026-11-21):** spans + `UseIndex`; Phase 01 rev 23/02 rev 8/43 rev 17 and CHANGELOG; independent compiler gate/commit. As built: `ExprKind::Field.name_span`, `TypeSegment.span`, declaration/param/pattern `name_span`s, `Def.name_span`, import spans, `Resolution::uses`, `CheckResult::field_accesses`, `ty::uses::UseIndex`; parser/resolver/use-index tests; nextest 1968/1968 and corpus 2249/2249. The `Resolution::field_def` sketch was dead and is removed from the Phase 02 spec; a struct-literal field initializer and a user-variant constructor use are not exact yet and are refused by rename. Use recording is unconditional in the compiler today (including the probe resolution); F0b measures its cost.
- **F0b (build/run adoption landed 2026-11-23):** `crates/analysis` with `Project`/`Frontend`/`Semantic`, overlay, staged diagnostics, in-process `import c`, the global-allocator rule, query API, panic recovery and the latency example; `tn check`, `tn build` and `tn run` consume it on the ordinary source-only path. Build/run share the driver's persisted `GenerationState` (generated namespaces restore across builds), apply the native-test text filter, and use the shared LLVM `emit_llvm_and_link`/entry/link-symbol/header-note helpers; build actions, codegen and linking stay in the driver. A `build.tn` target/action graph (actions first), public ABI, `--shared` and link inputs use the analysis path; `--keep-native-tests`, the frozen C backend and dump/lint/trusted/explain surfaces keep the old pipeline; the ABI manifest/baseline is shared. Gate: `crates/driver/tests/f0b.rs`, codegen 528, corpus 2290, nextest 2216, analysis parity; measured 77/202 ms at 12k lines (release, simple bodies).
- **F1 (landed 2026-11-21):** LSP v1 + VS Code extension; F0a/F0b landed and the Phase 56 rev 1 contract is adopted (T22 closed). `tools/lsp` (`typednative-lsp`, tower-lsp) serves diagnostics (staged front-end/semantic), hover, goto-definition and rename of locals/parameters over stdio with an overlay and UTF-16 positions; `editors/vscode` carries the client, grammar, configuration and commands. Compiler support is additive (`Frontend::source_id`, `analysis::normalize_path`, `Overlay::get`, `SourceMap::files`, `SourceFile::line_start`). Gate: 12 `tools/lsp` tests green (position/session/protocol/stdio), `tools` fmt/clippy/test green, `npm run compile` green; negative controls failed the capability and rename-refusal tests; the Extension Host smoke is manual. The F1 latency record (`tools/lsp/examples/latency.rs`, release, 12k lines) is 51.0 ms front end + 101.3 ms semantic; the stdio test's initialize+diagnostics is ~0.03 s.
- **F2 (landed 2026-11-21; method completion landed 2026-11-22, Phase 56 rev 6):** document symbols, semantic tokens, inlay hints and completion. Specification: Phase 56 rev 2/rev 6; Phase 29 rev 8. `crates/analysis` gained `document_symbols` (AST outline, exact `name_span` selection), `semantic_tokens` (lexer + resolved definitions, fixed legend, full only), `inlay_hints` (unannotated `let`/`const` type hints) and `completion`/`completion_with_text` (scope-approximate identifiers, fields and methods after `.`, line-start keywords, with the last-coherent-front-end fallback while typing). Member methods are table-derived and activation-aware: inherent/`implements`/inherited/default-interface methods, active extension packs and the compiler-builtin `string`/`Slice`/`[T]`/`[T; N]` methods; associated functions and inactive packs are excluded. `tools/lsp` advertises the four capabilities and maps the results; the VS Code client needs no change. `TypeAliasDecl.name_span` (Phase 01 rev 24) is the only span addition. Tests: 15 analysis (`symbols` 2, `tokens` 2, `inlay` 2, `completion` 9) + 9 LSP (5 session + 4 protocol; `tools` total 24 before F3); five negative controls failed the expected tests and were reverted; the rev-6 negative control disables the extension-activation filter and the `only_active_extensions` test fails. Gate: root fmt/clippy/nextest and `tools` gates green. Deferred: module-member completion, the compiler-builtin methods outside the Â§5.14.1 list, the fine applicability of an extension pattern, token delta/range, parameter-name hints.
- **F3 (landed 2026-11-21):** broad rename (fields, types, variants, free functions, consts,
  globals, generic parameters, local statics and import aliases) across the root package's modules,
  with alias-aware uses and import-path updates; six single-file quick fixes (import/qualify a missing
  name, `write` mark, remove the dotted optional/Result spelling, discard a `Result`, replace an
  unknown attribute). Specification: Phase 56 rev 3/rev 4, Phase 01 rev 25, Phase 02 rev 9.
  `crates/analysis/src/{rename,actions}.rs` plan the edits; the LSP maps them to
  `WorkspaceEdit`/`CodeAction`. A resolve error keeps an action-only front end for E0201 while the
  queries keep the last coherent one. Tests: parser/ty span tests, 17 rename + 7 action analysis
  tests and the session/protocol cases (`tools` total 28). Method/type-alias/overload rename remain
  later; rev 5 adds `prepareRename` (see the rev 5 boundary below).
- **Rev 5 (landed 2026-11-22):** `prepareRename` for the F3 rename targets.
  `Frontend::prepare_rename` shares the target resolution and validation with `rename_plan`; the LSP
  advertises `prepareProvider`, returns `RangeWithPlaceholder` for a renameable position, `null` when
  no declaration or alias is named, and the same request error as `rename` for a recognized refusal.
  Tests: 2 analysis cases, 1 session and 1 protocol case plus the capability assertion (`tools`
  total 30).
- **Rev 7 (landed 2026-11-22):** `textDocument/references` and `textDocument/documentHighlight` over
  the existing `UseIndex` (`Session::references`/`document_highlights`). References report the
  identifier-exact uses in real source files, add the declaration only on request, and include
  alias-bound uses; a coarse span and a synthetic/generated source are omitted. Highlights keep only
  the requested file and use kind `Text` (no access mode is recorded). The LSP advertises
  `referencesProvider` and `documentHighlightProvider`. Tests: 2 session and 1 protocol case plus the
  capability assertions (`tools` total 33); the negative controls ignore `includeDeclaration` and
  drop the same-file filter. Specification: Phase 56 rev 7, Section 5.16.
- **Rev 8 (landed 2026-11-22):** `textDocument/signatureHelp` over the checker's selected call
  target and the declared `fn_sigs`/`fn_param_defs`
  (`Frontend::signature_help`). The innermost call whose parentheses contain the position answers;
  the label names the parameters and their declared types (nominal types from the definition
  table), omits a method's receiver and tracks the active argument. One selected signature is
  returned. The LSP advertises `signatureHelpProvider` with `(`/`,` triggers and `,` retrigger.
  Tests: 7 analysis cases and 1 session + 1 protocol case plus the capability assertions (`tools`
  total 35); the negative controls pick the first containing call, remove the parentheses window and
  ignore the receiver offset. Specification: Phase 56 rev 8, Section 5.17.
- **Rev 9 (landed 2026-11-22):** `textDocument/formatting` through the compiler's formatter
  (`analysis::format_source`: parse, lexer trivia, `pretty::format_crate`). The buffer text (unsaved
  overlay when present) becomes one whole-document edit, or no edit when already canonical; a parse
  error yields no edit and range formatting is not advertised. The LSP advertises
  `documentFormattingProvider`. Tests: 2 analysis cases and 1 session + 1 protocol case plus the
  capability assertion (`tools` total 37); the negative controls format the disk text instead of the
  overlay and drop the parse-error guard. Specification: Phase 56 rev 9, Section 5.18.
- **Rev 10 (landed 2026-11-22):** `workspace/symbol` through `Frontend::workspace_symbols`, a
  flattened projection of `document_symbols` over every real source file. The query is a
  case-insensitive substring (empty returns all), answers are sorted by path/position, and each
  field or method carries its parent as `containerName`; synthetic/generated sources are absent and
  there is no `workspaceSymbol/resolve` or fuzzy ranking. The LSP advertises
  `workspaceSymbolProvider`. Tests: 1 analysis case and 1 session + 1 protocol case plus the
  capability assertion (`tools` total 39); the negative controls drop the name filter and the parent
  name. Specification: Phase 56 rev 10, Section 5.19. Rev 61 supersedes the "no resolve" part:
  `workspaceSymbolProvider` now advertises `resolveProvider`, resolving clients get URI-only nested
  symbols and `workspaceSymbol/resolve` fills the range; `tower-lsp-server` 0.22 / `lsp-types` 0.97
  replace the old stack.
- **Rev 11 (landed 2026-11-22):** rename of plain methods, module-local `type` aliases and
  `overload` groups/members. A method that fills an interface/virtual slot is refused (slot identity
  is later); an alias declaration comes from the AST and its uses from
  `Resolution::type_alias_uses` in its own source; a group rename edits the group and its calls, and
  a member rename also edits the group's member-list identifier and direct calls. `prepareRename`
  shares the same refusals. Tests: 23 analysis rename cases and 1 session case (`tools` total 40);
  the negative controls drop the method-over-`Self` preference, the overload member spans and the
  same-source alias filter. Specification: Phase 56 rev 11, Section 5.8.
- **Rev 12 (landed 2026-11-22):** a method rename follows the connected interface/virtual slot
  component (the interface closure, implementer methods, shared-implementer interfaces and the class
  vtable slot), and a dynamic interface/bound/default call is recorded as an exact use of the
  contract declaration. A slot component with a declaration outside the root package is refused.
  Tests: 28 analysis rename cases and 1 session case (a slot renamed from its contract,
  implementation and call); the negative controls drop the dynamic-call use record and the
  vtable-slot members. Specification: Phase 56 rev 12, Section 5.8.
- **Rev 13 (landed 2026-11-22):** module-member completion after a module import/alias (or a
  single-segment root module path), projecting the module's `ExportMap` from `ModuleGraph`. A
  named-declaration import is not a namespace, a local value shadows the module name, and a
  multi-segment path is not parsed backwards. Tests: 2 analysis cases and 1 session case (`tools`
  total 41); the negative controls drop the `ExportMap` projection and try the module before
  `type_at`. Specification: Phase 56 rev 13, Section 5.14.
- **Rev 14 (landed 2026-11-22):** hover documentation (the contiguous `//` block above a resolved
  declaration), one shared nominal-aware type text for hover/completion/inlay/signature, and the
  signature-help overload candidate list with `activeSignature`. Tests: 2 hover analysis cases, a
  nominal completion detail, a nominal inlay hint, the overload candidates in the signature test, 1
  session hover case and 1 protocol overload case (`tools` total 43); the negative controls drop the
  documentation extraction, use `TyCtx::display` in hover and return only the selected member.
  Specification: Phase 56 rev 14, Sections 5.6/5.13/5.14/5.17.
- **Rev 15 (landed 2026-11-22):** references keep one location per node, preferring the exact record
  over a coarse one; document highlights classify an assignment target `Write`, another
  value/field/storage use `Read`, and a method/type/variant/const `Text`, using an AST
  assignment-target set. Tests: 3 analysis cases, 2 `best_uses` units and 1 protocol read/write case
  (`tools` total 44); the negative controls filter only exact uses and force every highlight to
  `Text`. Specification: Phase 56 rev 15, Section 5.16.
- **Rev 16 (landed 2026-11-22):** inlay hints add a parameter-name hint before each explicit call
  argument of a checker-selected call (receiver excluded, self-naming argument skipped) and a type
  hint for a non-destructuring `for` binding and each `match`/`if let`/`while let` pattern binding,
  using the checker's recorded types at the `for`/pattern node. Tests: 3 analysis cases plus the
  updated unannotated-`let` case and the protocol case asserting `Type` and `Parameter` hints
  (`tools` total 44); the negative controls remove the recorded binding types and the self-naming
  check. Specification: Phase 56 rev 16, Section 5.13.
- **Rev 17 (landed 2026-11-22):** workspace symbols fuzzy-match the query (exact, prefix, a
  word-boundary run or camel/snake abbreviation, substring, gap-tolerant subsequence) and rank the
  results by class, skipped characters, name length and path/position; an empty query keeps
  path/position order and an absent/out-of-order character matches nothing. Tests: 3 `symbols`
  units, 1 analysis case, 1 session case and the extended protocol case (`wid`, `mw`); `tools` total
  45. The negative controls remove the abbreviation match and the preserved order. Specification:
  Phase 56 rev 17, Section 5.19.
- **Rev 18 (landed 2026-11-22):** `renameOutsideRootPackage` and `renameSplitSharedImplementers`
  are `initializationOptions` (VS Code settings) that default off. The first lets a rename edit a
  dependency's real files while a synthetic source stays refused; the second splits an interface
  contract from an unrelated same-name interface by duplicating the shared implementer, refusing a
  virtual/recursive implementer and a selection on the implementer itself. Tests: the analysis
  opt-in/split cases (the split applies the plan and re-checks it), the session configured cases and
  the protocol `initializationOptions` case; `tools` total 48 and `npm run compile` green. The
  default refusal/join behaviors remain pinned. Specification: Phase 56 rev 18, Sections 5.8.3/5.8.5.
- **Rev 19 (landed 2026-11-22):** `textDocument/rangeFormatting` formats the whole buffer and
  returns only the line hunks that intersect the range; `FormattingOptions` changes the indentation
  unit (`insertSpaces`/`tabSize`), the final newline and extra trailing newlines, with the defaults
  byte-identical to `tn fmt`. Tests: 2 analysis cases, 1 session case and the extended protocol
  case; `tools` total 49. The negative controls check a canonical range and a range containing the
  change. Specification: Phase 56 rev 19, Section 5.18.
- **Rev 20 (landed 2026-11-22):** `diagnosticProvider` with `textDocument/diagnostic` and
  `workspace/diagnostic` answers from the latest analysis set; the result id is the analysis
  generation, so `unchanged` is reported for the same id, and push remains available. Tests: the
  protocol pull case and the capability assertions; `tools` total 50. Specification: Phase 56 rev 20,
  Section 5.5.
- **Rev 21 (landed 2026-11-22):** `callHierarchyProvider` with `prepareCallHierarchy`,
  `incomingCalls` and `outgoingCalls`: a function/method declaration is one item, the edges are the
  call expressions whose checker-selected target is the definition (including a dynamic interface
  call's contract), and the analysis walks the AST per request (no second index). Tests: 2 analysis
  cases, 1 session case and 1 protocol case; `tools` total 52. Specification: Phase 56 rev 21,
  Section 5.20.
- **Rev 22 (landed 2026-11-22):** `npm run package` builds a `.vsix` with the release server bundled
  under `server/<platform>-<arch>/`; the extension uses it only when `typednative.server.path` is the
  default. The packaging run produced a 4.18 MB `.vsix`; no binary or `.vsix` is committed.
  Specification: Phase 56 rev 22, Section 5.21.
- **Rev 23 (landed 2026-11-22):** the server registers every workspace folder and switches the
  analyzed project to the folder of the file being edited; `workspace/didChangeWorkspaceFolders`
  updates the set and removing the active folder falls back to the first remaining. One project is
  analyzed at a time; simultaneous compilations are deferred. Test: the protocol two-folder switch
  case; `tools` total 53. Specification: Phase 56 rev 23, Section 5.22.
- **Rev 24 (landed 2026-11-22):** the packaged `.vsix` carries the extension's runtime dependencies
  (`vscode-languageclient` and its transitive dependencies), because `tsc` leaves the `require` in
  the compiled client; `scripts/verify-package.mjs` checks the client, the dependency and the
  platform server. The rev 22 package used `--no-dependencies` and failed to activate
  (`Cannot find module 'vscode-languageclient/node'`). The package is 325 files (4.64 MB).
  Specification: Phase 56 rev 24, Section 5.21.

- **Rev 25 (landed 2026-11-22):** hover and completion cover the compiler-known members that have no
  `Def`: native value members (string, Slice, array, TypeSet, pointers, Pinned, RawColumn, distinct,
  fieldless `@repr` enum, `Result.map_error`, Atomic, Shared), type-level members/properties/meta
  queries, and the 20 declaration attributes. Completion adds the type-receiver position (associated
  functions, enum variants, type members) and the `@` attribute position; hover synthesizes the
  signature/description, fixes a builtin's placeholder span and reports a parameter/local declaration
  type. Tests: `crates/analysis/tests/members.rs` and the hover case in `tests/frontend.rs`;
  `cargo test -p analysis` green. Specification: Phase 56 rev 25, Sections 5.6/5.14.

- **Rev 28 (landed 2026-11-22):** the typed-expression index makes hover/completion cover literals,
  operators, indexes, tuple elements, vector swizzles, range bounds and chained calls; `typetext`
  names nominal types inside functions/ranges/type sets/packs/vectors; vector/tuple/range members and
  the prelude builtin signatures are in `members.rs`; semantic tokens prefer a resolved name over a
  keyword spelling; the grammar/language-configuration bugs are fixed. Tests: `tests/coverage.rs`,
  `tests/members.rs`, `tests/tokens.rs`. Specification: Phase 56 rev 28, Sections 5.6/5.12/5.14.

- **Rev 29 (landed 2026-11-22):** completion at `import` offers the standard-library paths, loaded
  modules and every root-package `src` module, filtered by the typed path; hover on an import path
  shows the module/imported declaration. Opening/editing a `.tn` file makes it the analysis input, so
  an unimported module gets its own diagnostics; closing falls back to the most recent open file or
  the folder input. Tests: `tests/completion.rs` import cases and the protocol opened-module case.
  Specification: Phase 56 rev 29, Sections 5.6/5.14/5.27.
- **Rev 30 (landed 2026-11-22):** spanned child notes become `relatedInformation` with the
  compiler's note text and spanless notes are appended to the message; the worker runs on the
  driver's 256 MiB stack. The whole corpus is a parity case: `tools/lsp/tests/corpus.rs` compares
  `Session` with `Project::analyze` for all fixtures, and `analysis_parity.rs` compares the
  analysis/`tn check` headers with the old compiler pipeline. Specification: Phase 56 rev 30,
  Sections 5.3/5.5.
- **Rev 31 (landed 2026-11-22):** after `import alloc.array.` the module's exported declarations are
  offered (`Array`, ...) and the last-segment range completes `import alloc.array.Array`; a loaded
  module uses `ExportMap`, an unloaded/stdlib module is parsed on demand. Specification: Phase 56
  rev 31, Section 5.14.6.
- **Rev 32 (landed 2026-11-22):** group/alias imports, auto-import with `additionalTextEdits`,
  struct-literal fields, variants, type and attribute positions, snippets/resolve, contextual
  keywords, and multi-segment module members (`core.cmp.`). Specification: Phase 56 rev 32,
  Sections 5.14.2/5.14.6/5.14.7.

- **Rev 33 (landed 2026-11-22):** navigation (declaration, implementation, type hierarchy,
  selection ranges and document links), read-only virtual standard-library documents
  (`typednative-stdlib:`/`typednative/stdlibContent`), `/* ... */` and type-only hover documentation,
  and per-signature documentation, generic substitution and function values in signature help.
  Specification: Phase 56 rev 33, Sections 5.6/5.7/5.17/5.27/5.28.
- **Rev 34 (landed 2026-11-23):** inlay access/handle/closure labels and the extension surface
  (manifest schema, snippets, status bar, `fmt`/`lint`/`explain` tasks, problem matchers,
  `typednative.reanalyze`, configuration sync). Specification: Phase 56 rev 34, Sections
  5.2/5.13/5.26/5.29.
- **Rev 35 (landed 2026-11-23):** semantic-token modifiers, range/delta requests and the missing
  token sources. Specification: Phase 56 rev 35, Section 5.12.
- **Rev 36 (landed 2026-11-23):** module-alias rename and the standard-library virtual reference.
  Specification: Phase 56 rev 36, Sections 5.8.4 and 5.16.1.
- **Rev 37 (landed 2026-11-23):** live analysis settings, the server command line and incremental
  synchronization. Specification: Phase 56 rev 37, Section 5.29.
- **Rev 62 (landed 2026-11-23):** live rename options. `workspace/didChangeConfiguration` updates
  every session and the already analyzed front end, then refreshes. Specification: Phase 56 rev 62,
  Section 5.8.5.
- **Rev 38 (landed 2026-11-23):** the W0302 `DiagnosticTag.Unnecessary`. Specification: Phase 56
  rev 38, Section 5.5.6.
- **Rev 39 (landed 2026-11-23):** the linear coarse-hunk fallback for range formatting on a very
  large file. Specification: Phase 56 rev 39, Section 5.18.
- **Rev 40 (landed 2026-11-23):** `didChangeWatchedFiles` reanalyzes only for a `.tn` source,
  `package.tn.json` or `build.tn`. Specification: Phase 56 rev 40, Section 5.2.4.
- **Rev 57 (landed 2026-11-23):** the per-project analyzed-source hash cache and the per-file
  watched-file invalidation (`Change::RefreshProject`, unchanged bytes are a hit, a manifest
  reanalyzes every project). Specification: Phase 56 rev 57, Section 5.2.4/5.29.4.
- **Rev 58 (landed 2026-11-23):** the owned `CallHierarchyIndex` built once per generation and
  reused by `prepare`, `incoming` and `outgoing`. Specification: Phase 56 rev 58, Section 5.20.3.
- **Rev 41 (landed 2026-11-23):** `codeAction/resolve` with the deferred `data` payload. Specification:
  Phase 56 rev 41, Section 5.15.1.
- **Rev 42 (landed 2026-11-23):** the per-`(generation, path)` semantic-token cache and the range
  filter over it. Specification: Phase 56 rev 42, Section 5.12.3.
- **Rev 43 (landed 2026-11-23):** `TypeSegment.args_span` and the generic-delimiter token split.
  Specification: Phase 56 rev 43, Section 5.12.2.
- **Rev 44 (landed 2026-11-23):** analysis work-done progress and the `$/cancelRequest` protocol
  evidence. Specification: Phase 56 rev 44, Sections 5.9.2/5.30.
- **Rev 45 (landed 2026-11-23):** `workspace/willRenameFiles` and `Frontend::module_move_plan` for a
  moved module. Specification: Phase 56 rev 45, Section 5.31.
- **Rev 46 (landed 2026-11-23):** numeric-widening and promoted-operator inlay hints over
  `CheckResult::numeric_coercions` and the recorded result type. Specification: Phase 56 rev 46,
  Section 5.13.
- **Rev 47 (landed 2026-11-23):** the E4305 `internal`/`export` visibility quick fix over the
  compiler's "not exported" note, with edits grouped by real file and a deferred `WorkspaceEdit`.
  Specification: Phase 56 rev 47, Sections 5.15.1/5.15.9.
- **Rev 48 (landed 2026-11-23):** the VS Code `TestController` for `@test` functions, with lexical
  discovery and one `tn test --filter ... --exact` process per test. Specification: Phase 56 rev 48,
  Section 5.32.
- **Rev 49 (landed 2026-11-23):** the diagnostic `codeDescription` link and the `typednative-doc`
  explanation document, over the `diag::explain` table shared with `tn explain <CODE>`
  (Phase 00 rev 5). Specification: Phase 56 rev 49, Section 5.5.7.
- **Rev 50 (landed 2026-11-23):** the full `workspace/diagnostic` scan over every `.tn` under the
  workspace folders, with per-generation caching. Specification: Phase 56 rev 50, Section 5.5.8.
- **Rev 51 (landed 2026-11-23):** the checker-selected overload member at group calls, its
  `UseKind::OverloadCall` use-index entry, the same-source member rename edit and the cross-module
  reference-only rule. Specification: Phase 56 rev 51, Sections 5.8.3/5.16.
- **Rev 52 (landed 2026-11-23):** cooperative analysis cancellation: a `window/workDoneProgress/cancel`
  on the analysis token sets `diag::cancel`, the parser/resolver/checker item loops and the semantic
  stage boundaries poll it, a cancelled generation publishes nothing and ends the token with
  `analysis cancelled`. Specification: Phase 56 rev 52, Sections 5.9.3/5.30.
- **Rev 53 (landed 2026-11-23):** `untitled:` buffers: a virtual absolute path under the system
  temporary directory, `Project::new_virtual` (synthetic package, no manifest discovery), the
  path/URI maps for every protocol result, the close clear and the analysis/session/protocol tests.
  Specification: Phase 56 rev 53, Section 5.33.
- **Rev 54 (landed 2026-11-23):** simultaneous multi-root analysis: one worker/`Session` per folder,
  per-project overlays/generations/diagnostics, merged push/pull diagnostics, path-routed queries,
  merged workspace symbols, folder add/remove workers and the merged-overlay workspace scan.
  Specification: Phase 56 rev 54, Section 5.22.
- **Rev 55 (landed 2026-11-23):** coordinated pull diagnostics: per-project result ids and the
  `relatedDocuments` map for the other files of the same project. Specification: Phase 56 rev 55,
  Sections 5.5.5/5.5.9.
- **Rev 56 (landed 2026-11-23):** the custom `typednative/diagnosticsInRange` request: the project's
  published diagnostics for the document filtered by a UTF-16 half-open range, with a cursor query
  and the project result id. Specification: Phase 56 rev 56, Section 5.5.10.
- **Rev 63 (landed 2026-11-23):** the persistent compilation type cache: a coherent `FrontendData`
  keyed by the reachable-source hashes, the type-affecting options and a deterministic package hash,
  reusing resolution and the whole-crate type check while still running the semantic stage.
  Specification: Phase 56 rev 63, Section 5.36.
- **Rev 64 (landed 2026-11-23):** the `DiagnosticTag.Deprecated` mapping for W3202, fed by the
  Phase 32 rev 12 `@deprecated` marker, plus the W3202 explanation. Specification: Phase 56 rev 64,
  Section 5.5.6.
- **Rev 65 (landed 2026-11-23):** F0b build/run adoption: `tn build`/`tn run` run the ordinary
  front end/semantic stages through `analysis::Project`, share the persisted `GenerationState`,
  apply the native-test text filter, and use the shared LLVM emission/link helpers. A `build.tn`
  target/action graph (actions first), public ABI, `--shared` and link inputs use the analysis path;
  the C backend and `--keep-native-tests` remain old-pipeline fallbacks; the ABI manifest/baseline is
  shared (rev 68). Specification: Phase 56 rev 65, Section 5.37.
- **Rev 66 (landed 2026-11-23):** thread-safe analysis state: `Symbol` is `Arc<str>`, the shared
  parse/type caches are `Arc<Mutex<...>>`, `Project` is `Send + Sync`, and two independent projects
  (or two sharing the caches) analyze on separate threads. Specification: Phase 56 rev 66,
  Section 5.38.
- **Rev 67 (landed 2026-11-23):** non-local documents and remote editing: `VirtualDocuments`
  (client URI <-> virtual `.tn` path), open/change/save/close and every query/edit result mapped
  through the client URI; a remote document is a virtual single-file project. Specification:
  Phase 56 rev 67, Section 5.39.
- **Rev 68 (landed 2026-11-23):** the ABI manifest/baseline helper is shared by the old pipeline,
  `tn check --emit-abi` and the build/run path; `--emit-abi` writes `<output>.tnabi`, the baseline
  comparison reports E5314/E5315/E5311 before codegen. Specification: Phase 56 rev 68, Section 5.37.
- **Rev 71 (landed 2026-11-24):** `tn build`/`tn run` answer `--trusted-report` from the analysis
  result through `print_trusted`, before entry validation/codegen; a front-end error suppresses the
  listing. Specification: Phase 56 rev 71, Section 5.37.
- **Rev 70 (landed 2026-11-24):** per-module type-result reuse: a body-only edit with matching
  declaration fingerprints and definition sequence reuses the unchanged modules' checked results, the
  `TyCtx` universe and cached tables; `<prelude>` is re-checked and a body edit that moves a
  crate-global `DefId` falls back. Specification: Phase 56 rev 70, Section 5.36.
- **Rev 69 (landed 2026-11-23):** `tn check --trusted-report` prints the resolved `trusted` listing
  from the analysis result, and `tn lint context` reports W5101 plus its summary through the analysis
  front end; `print_trusted`/`report_context_uses` are shared, and `tn lint trusted`/an unknown lint
  keep the old pipeline. Specification: Phase 56 rev 69, Section 5.37.

### Readiness checklist

- [x] Every prospective rule traces to an accepted Design decision or a documented boundary.
- [x] No `OPEN` item blocks the portion to be specified: T22 closed by Phase 29 rev 7 + Phase 56 rev 1.
- [x] `DEFERRED` items have an explicit v1 boundary.
- [x] Applicable syntax/span rules are determined (`T4.2`); language semantics are Not applicable.
- [x] Applicable invalid conditions have a stage and result.
- [x] Interactions with existing rules are identified at decision level.
- [x] Permitted divergence is bounded; internal choices are marked `INTERNAL`.
- [x] Cases include positive, negative, boundary and counterexamples.
- [x] Two independent authors can derive compatible rules for **F1** from Phase 56 rev 1; F0a/F0b are landed.

**Result: F1, F2 and F3 landed.** F0a/F0b are landed and T22 is closed (Phase 29 rev 7 + Phase 56 rev 1); F1 (LSP v1 and the VS Code client, Phase 56 rev 1) and F2 (document symbols, semantic tokens, inlay hints and completion, Phase 56 rev 2 + Phase 29 rev 8) are delivered. F3 (broad rename and six quick fixes) landed with Phase 56 rev 3/rev 4, Phase 01 rev 25 and Phase 02 rev 9; W12-W14 are the implementation and W15 the documentation/status gate. Rev 5 (Phase 56 rev 5, W16) adds `prepareRename` for the same rename targets; rev 6 (Phase 56 rev 6, W17) adds method completion after `.`; rev 7 (Phase 56 rev 7, W18) adds references and document highlights; rev 8 (Phase 56 rev 8, W19) adds signature help; rev 9 (Phase 56 rev 9, W20) adds formatting; rev 10 (Phase 56 rev 10, W21) adds workspace symbols; rev 11 (Phase 56 rev 11, W22) adds method, type-alias and overload rename; rev 12 (Phase 56 rev 12, W23) follows interface/virtual slots; rev 13 (Phase 56 rev 13, W24) adds module-member completion; rev 14 (Phase 56 rev 14, W25) adds hover documentation, shared type text and overload candidates; rev 15 (Phase 56 rev 15, W26) adds coarse references and access-mode highlights; rev 33 (Phase 56 rev 33, W46-W47) adds navigation and virtual standard-library documents and completes hover/signature help; revs 34-38 add the inlay labels and extension surface, semantic-token modifiers/range/delta, module-alias rename, live settings/incremental sync and the W0302 tag; rev 39 adds the linear range-format fallback; rev 40 filters watched-file events; rev 41 defers the quick-fix edit through `codeAction/resolve`; rev 42 caches semantic tokens per generation/path; rev 43 splits generic `>>` delimiters; rev 44 reports analysis progress and exercises request cancellation; rev 45 rewrites imports when a module file is moved; rev 46 shows an implicit numeric widening and a promoted operator result in inlay hints; rev 47 adds the E4305 cross-file visibility quick fix; rev 48 adds the VS Code Test Explorer for `@test` functions; rev 49 links a written diagnostic-code explanation through `codeDescription` and `typednative/explain`; rev 50 scans every workspace `.tn` file for `workspace/diagnostic`; rev 51 records the member selected by an overload-group call and uses it in rename/references; rev 52 cancels a running analysis cooperatively; rev 53 analyzes `untitled:` buffers; rev 54 analyzes every workspace folder simultaneously; rev 55 coordinates the related files of a project in a pull report; rev 56 adds the range-limited diagnostic request; rev 57 compares a watched-file event's bytes with the project's analyzed source cache and reanalyzes only the affected project; rev 58 builds one call-hierarchy index per generation and reuses it for prepare/incoming/outgoing; rev 59 adds the launch-only `typednative` debug configuration (build with `tn`, run the executable); rev 60 reuses pristine parsed ASTs across generations through a persistent parse cache; rev 61 upgrades the protocol stack and adds `workspaceSymbol/resolve`; rev 62 applies rename opt-in changes to the live front end.
