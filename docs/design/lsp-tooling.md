# LSP and Editor Tooling â€” Design

> **Status:** Design draft, 2026-11-21, **not normative**.
> **Owner:** editor tooling.
> **Related:** Phase 56 (LSP v1 contract, which supersedes Phase 29 Â§5.2), Phase 01 (AST spans), Phase 02 (`Def`/`Resolution`), Phase 43 (imports), Phase 44 (`build.tn`/`GenerationState`), Phase 49C (`import c`), Phase 00 rev 4 (no CI).
> **Scope of this document:** intended behavior, decisions, invariants, limits and open items. A feature Plan maps the contract; a Specification is written only when a frozen phase changes or the tooling contract becomes normative.

## 1. Purpose

Give TypedNative a usable editor experience through an LSP server and a VS Code extension, built on a reusable semantic API of the compiler.

The first result is a **v1 LSP** with diagnostics, hover, goto-definition and rename of locals/parameters. The design also covers the later increments (completion, document symbols, semantic tokens, inlay hints, code actions and cross-module rename), but they are not part of v1.

DAP/debugger, pretty-printing for a debugger, REPL and playground are **separate designs**. They share the analysis API, not this protocol. Rev 59 adds a launch-only debug configuration (build with `tn` and run the executable); it is not a source-level DAP debugger.

## 2. Non-goals

- No language-semantics change. The design adds no syntax, type rule or runtime behavior.
- No codegen/link diagnostics in the editor. The server does not invoke clang, link executables or execute build actions.
- No source-level debugger, DAP debugger, REPL or playground in this design. Rev 59 adds a
  launch-only configuration that builds with `tn` and runs the executable; breakpoints never stop.
- No package manager, workspace-folder selection or a remote file-system provider in v1. Non-local
  document URIs (`untitled:`, `vscode-remote:` and other virtual schemes) are accepted as virtual
  single-file projects (rev 67); remote sibling imports and remote workspace enumeration are future
  work.
- No CI change. The repository has no CI (Phase 00 rev 4); gates are manual.
- No new dependency in the compiler workspace. Only the separate `tools/` workspace may use external crates.

## 3. Terminology

- **Project** â€” persistent editor-side state: root, overlay, file hashes, package/build-graph cache and `GenerationState`. It survives between analyses.
- **Compilation** â€” one fresh semantic run created by `analyze()`: `SourceMap`, `Handler`, `DefTable`, `Resolution`, `CheckResult`, HIR/MIR and analyses. It is discarded on completion or panic.
- **Frontend stage** â€” lex, parse, package resolution, module discovery, item-level expansion, probe + second resolution, `ty::check_configured`.
- **Semantic stage** â€” HIR lowering, MIR lowering and the semantic analyses (ownership, liveness, access, initialization, contracts, lifecycle, escape, storage, drops, verifier).
- **Overlay** â€” map from canonical source path to in-memory text for an open buffer.
- **Use index** â€” `DefId -> [UseSite]`, built per analysis from the resolver maps and ASTs.
- **Name span** â€” the source span of the identifier that names a declaration, distinct from the span of the whole declaration.
- **v1** â€” diagnostics, hover, goto-definition and rename of locals/parameters.

## 4. Current state and constraints

### 4.1 Phase 29 and existing tooling

`docs/plans/phase-29-tooling-optimization-mlir.md` rev 7 is **Deferred**; its Â§5.2 LSP contract is superseded by **Phase 56** (`docs/plans/phase-56-editor-tooling.md`). Phase 56 rev 1 adopts LSP over stdio with diagnostics, hover, goto-definition and rename of locals/parameters, staged analysis and `tools/lsp`/`editors/vscode`. Phase 29 keeps completion and inlay hints, the debugger/profiler, MIR/LLVM optimizations and the MLIR spike. `tn fmt` and `tn test` are implemented; there is no LSP, DAP, REPL or playground code in `crates/`.

This design revives the LSP portion in a staged form. It does not revive the deferred optimizations.

### 4.2 Compiler shape

- The workspace has 23 crates with zero external dependencies (`std` plus workspace path crates); `crates/analysis` is the compiler-side editor API. Editor tooling (`tools/lsp`, `editors/vscode`) lives outside the workspace.
- `driver` is the `tn` binary. `driver::pipeline::run_inner` mixes front-end, `build.tn`, C-import generation, action execution, codegen and link.
- `driver::session::Session` bundles `SourceMap`, diagnostic `Handler`, file fingerprints, the demand-driven `analyses::db::Db` and `build::GenerationState`.
- `crates/build` depends only on `span`, `diag`, `pkg`, `ast`, `parser`, `symbol` and `ffi-c`; it does not depend on `codegen-*` or `link`.
- `symbol::Symbol` is `Arc<str>` and is `Send + Sync`. Compiler state can cross threads; the LSP still keeps one worker per project, and the shared parse/type caches use `Arc<Mutex<...>>`.
- `DefId` is a session-local allocation index. It must not be a persistent cache key; `BodyKey` and qualified paths are the stable keys.

### 4.3 `tn check` and `import c`

`tn check` runs the complete semantic pipeline and skips declared build actions, codegen and link. It still runs the Phase 49C `import c` pre-discovery stage: `build::cimport::generate_with_cache` invokes the in-process `ffi-c` translator, checks the `ActionKey` cache, and records the generated namespace in `GenerationState`. It **does not run clang/libclang and does not start a process**; `crates/build/src/cimport.rs` states this and `C_IMPORT_TOOL_IDENTITY` is `typenative-ffi-c/1`. `prune` is false for check.

The LSP mirrors `tn check`. It may write generated namespaces and action-cache entries under the compiler's cache, never user sources.

### 4.4 Span and index gaps (closed by F0a)

F0a landed on 2026-11-21 (Phases 01 rev 23, 02 rev 8 and 43 rev 17):

- `ExprKind::Field` carries `name_span` and `TypeSegment` carries `span`;
- every declaration that names something carries the identifier span, as do
  `Param` and `PatKind::Binding`;
- `Def` carries `name_span` (distinct from `Def::span`);
- `ImportDecl`/`CImportDecl` and `ImportBinding` carry the path-segment and
  alias spans;
- resolution records `Resolution::uses` (`UseSite { def, node, span, exact,
  kind }`), the type checker records `CheckResult::field_accesses` and the
  exact method-name span, and `ty::uses::UseIndex` groups them by `DefId`.

Two categories still have a coarse use span (`exact: false`): a user-variant
constructor and a struct-literal type name. v1 rename refuses them. A
`StructLit` field initializer is not indexed yet; rename of fields is a later
stage (D8).

`ExprKind::Path(Symbol)` has an identifier-level `Expr::span`, so local and
parameter rename is supported by the use index.

### 4.5 Latency premise

Measured with `tn check` on synthetic packages, warm, simple bodies (this is a **lower bound**, not a guarantee for real code):

| Scenario | Lines / functions | Warm time |
|---|---:|---:|
| small fixture | 11 / 1 | 16â€“19 ms |
| synthetic medium | 2,125 / 400 | 114â€“119 ms |
| synthetic larger | 10,305 / 2,000 | 478â€“487 ms |

Cold runs were 240 ms and 583 ms; process startup is ~16 ms. Real code with generics and collections may be slower. A full analysis on every edit at 10k lines does not fit a 200 ms debounce, so the API is staged from the start.

## 5. Decisions

### D1 â€” LSP first; DAP/REPL later

The first deliverable is an LSP and a VS Code extension. DAP/debugger, pretty-printing, REPL and playground get separate designs. They reuse `crates/analysis`; they do not expand this protocol.

### D2 â€” Repository placement

- `crates/analysis` â€” new compiler-side semantic API, inside the zero-dependency workspace.
- `tools/lsp` â€” new LSP server in a **separate Cargo workspace** under `tools/`.
- `editors/vscode` â€” VS Code extension (TypeScript), not a Cargo crate.
- The root workspace gets `exclude = ["tools"]`.
- `tools/Cargo.toml` is its own workspace; `tools/Cargo.lock` is committed; `tower-lsp-server`, `tokio`, `serde`/`serde_json`/`lsp-types` are pinned exactly there. The root `Cargo.lock` is unchanged.

### D3 â€” `crates/analysis` scope

`analysis` owns `Project`, `Compilation`, the overlay, the staged pipeline and the query API. It runs through MIR and the semantic analyses, but **never** codegen, link, clang, build-action execution or `driver` CLI options.

Dependencies: `span`, `symbol`, `diag`, `lexer`, `ast`, `parser`, `resolve`, `ty`, `hir`, `mir`, `analyses`, `pkg`, `build` (which brings `ffi-c`). No `codegen-c`, `codegen-llvm`, `link` or `driver`.

`crates/analyses` remains the MIR-pass library; `crates/analysis` is the orchestrator/query layer. The names are distinct by role.

### D4 â€” Staged analysis

The API exposes two stages:

```text
analyze_frontend()  -> frontend diagnostics, types, defs, resolution, modules
analyze_semantics() -> HIR/MIR/analyses diagnostics
```

The server publishes frontend diagnostics immediately, then schedules the semantic stage in the background. A newer edit cancels the previous generation.

Targets to measure after extraction, not guarantees: frontend <= 100 ms and full analysis <= 500 ms on 10k lines. If the frontend target is missed, parse/type caches are added; a stdlib cache is a later optimization.

### D5 â€” Overlay

The overlay covers `.tn` source files (root and imported modules). `package.tn.json` and `build.tn` are read from disk in v1; saving them triggers a reload/reanalysis. A full in-memory manifest/build graph is deferred.

Overlay text takes precedence over disk for analysis. File hashes used by caches derive from the effective text.

### D6 â€” `import c` mirrors `tn check`

The analysis uses the same `build::cimport::generate_with_cache` path as `tn check`:

- in-process `ffi-c`, no clang/libclang, no subprocess;
- `ActionKey` cache and `GenerationState`;
- `prune = false`;
- a missing header, invalid capability or translation failure becomes the ordinary diagnostic;
- generated artifacts are compiler cache, never user source.

This preserves diagnostic parity for FFI projects. A read-only/degraded mode is not the default; it could be an explicit configuration if a future need appears.

### D7 â€” Spans before queries; no textual rename

`name_span` is added before `def_at`/`def_span`/hover/semantic tokens/rename are implemented:

- Phase 01: `ExprKind::Field` carries the field-name span; `TypeSegment` carries its identifier span; declarations, parameters and pattern bindings carry `name_span`.
- Phase 02: `Def` carries a `name_span` (decided: a field on `Def`; synthesized prelude definitions set it equal to `span`).
- Phase 43: `ImportBinding` carries the local-alias span and the path-segment spans.

A `UseIndex` is built per analysis from `Resolution::uses` (value/type/const/storage/variant occurrences), `CheckResult::field_accesses` and the selected method calls (`method_calls` + the exact callee name span). It is derived data; rename never falls back to text search. A symbol category without an exact name span is refused with a clear message, and a site with `exact: false` is never edited.

### D8 â€” Rename stages

1. Locals and parameters (identifier-level `ExprKind::Path` spans).
2. Declarations whose `name_span` exists; same-file edits.
3. Fields and type paths after their spans land; cross-module edits and import/alias updates.
4. Members/methods with collision handling; refusal for stdlib and external symbols.

`textDocument/rename` uses `UseIndex`; an edit is complete or refused, never partial.

### D9 â€” v1 feature set

v1: diagnostics, hover (type and declaration), goto-definition, rename of locals/parameters.

Later: completion, document symbols, semantic tokens, inlay hints, code actions, cross-module/field/type rename.

Hover documentation is also later unless the existing comment/trivia table gives a reliable doc block without new AST work.

### D10 â€” Worker thread and panic recovery

The LSP server runs a dedicated worker thread that owns `Project` and creates a fresh `Compilation` per `analyze()`. `Project` and the shared caches are now `Send + Sync` (`Symbol` is `Arc<str>`, caches are `Arc<Mutex<...>>`), so two independent projects can also be analyzed on separate threads; requests and responses still use plain owned data.

`Project` persists only root, overlay, file hashes, package/build-graph cache and `GenerationState`. On panic, the worker catches it, discards the `Compilation`, restores the `GenerationState` snapshot if needed, reports an internal diagnostic, and continues. A test injects a panic and verifies the next analysis.

### D11 â€” Protocol and positions

LSP over stdio. v1 uses full document sync (VS Code sends the full text); incremental sync is an optimization. Positions are UTF-16 code units; the server converts byte spans with the `SourceMap` line table. Document URIs are `file:` paths or non-local virtual documents (`untitled:`, `vscode-remote:` and other schemes) mapped to never-written `.tn` paths; the server never reads or writes a remote filesystem (rev 67).

### D12 â€” Tests and gates

The primary gate is diagnostic parity with `tn check`, including overlay behavior:

- an in-memory buffer with the same text as disk produces the same diagnostics;
- different text wins over disk;
- package and single-file modes;
- FFI with a generated namespace, and FFI without one;
- panic recovery;
- latency measurements for both stages.

Protocol tests run over an in-memory duplex. VS Code is a manual smoke test in the Extension Host.

### D13 â€” No CI

Phase 00 rev 4 leaves CI postponed. The gates are manual: root workspace fmt/clippy/tests/corpus plus `tools` workspace build/test. No CI pipeline is promised.

## 6. Architecture

```text
crates/
  analysis/          Project, Compilation, overlay, staged pipeline, queries
  driver/            binary; keeps build-action execution, codegen and link

tools/               own Cargo workspace (root exclude = ["tools"])
  Cargo.toml
  lsp/               typednative-lsp binary (tower-lsp-server)
  dap/               later

editors/
  vscode/            extension client, language configuration, TextMate grammar
```

Boundary rules:

- `driver` calls `analysis` for the shared front-end/semantic stage, then continues to HIR/MIR/codegen/link in its existing order. There is one implementation of the semantic order.
- `tools/lsp` depends on `analysis` by path; it never depends on `driver`, codegen or link.
- `editors/vscode` speaks LSP only.
- No crate under `crates/` depends on `tools/`.

## 7. Analysis API

Illustrative shape (exact Rust types are implementation-defined):

```text
Project {
    root: PathBuf,
    overlay: HashMap<PathBuf, String>,
    file_hashes: HashMap<PathBuf, String>,
    build_cache: ...,
    generations: GenerationState,
}

Project::set_buffer(path, text)
Project::close_buffer(path)
Project::analyze_frontend() -> FrontendSnapshot
Project::analyze_semantics(frontend) -> SemanticSnapshot

FrontendSnapshot {
    diagnostics,
    source_map,
    defs, resolution, check,
    modules, package_graph, build_graph,
    use_index,
}

Analysis queries (v1):
    diagnostics()
    type_at(file, byte)
    def_at(file, byte)
    name_span(def)
    declaration_span(def)
    references(def)       // for references and v1 rename
    signature_help(file, byte)
    format_source(name, text)
    workspace_symbols(query)
```

Later queries: `completions`, `document_symbols`, `semantic_tokens`, `inlay_hints`, `code_actions`.

The worker converts `Span`/`TyId`/`DefId`/`Symbol` into owned protocol data before responding. `DefId` values are valid only within one `FrontendSnapshot`.

## 8. Overlay contract

- `didOpen` inserts the buffer; `didChange` replaces it (full sync).
- `didSave`: if the saved text equals the buffer, remove the overlay; otherwise keep the overlay until the next save.
- `didClose`: remove the overlay and reanalyze from disk.
- `workspace/didChangeWatchedFiles`: compare an event's bytes with the project's analyzed source cache
  and reanalyze only the affected project (rev 57); a manifest event reanalyzes every project.
- Overlay paths are canonicalized to the same form as `pkg`/`resolve` ownership lookups.
- Analysis-time file hashes and action keys use the effective (overlay) text.
- `package.tn.json` and `build.tn` are not overlaid in v1.

## 9. Latency and staged publication

The measurements in Â§4.5 are a lower bound. F0b repeats them after extraction with `analyze_frontend` and `analyze_semantics`, and F1 records the numbers in the plan. Real-code fixtures (generics, collections) are added to the benchmark before the targets are treated as acceptance criteria.

Publication order:

1. `analyze_frontend` result: syntax, resolution and type-check diagnostics; hover/goto/rename queries.
2. `analyze_semantics` result: ownership/move/access/drop diagnostics and any semantic-only queries.

If a new edit arrives, the server increments the generation, cancels the semantic task if possible, and ignores stale responses. Frontend diagnostics are never blocked by the semantic pass.

If the frontend target is missed, add a content-hashed parse/AST cache and reuse the package/build graph while inputs are unchanged. A stdlib parse/check cache is a later, separately measured optimization.

## 10. LSP lifecycle

- `initialize` advertises full sync, diagnostics, hover, definition, references, document highlights, signature help and rename; later capabilities are added with their features.
- `textDocument/didOpen|didChange|didSave|didClose` update the overlay and schedule analysis.
- `textDocument/publishDiagnostics` is sent for the current generation; a newer generation clears stale diagnostics.
- `textDocument/hover` returns the type and declaration text; docs are deferred.
- `textDocument/definition` returns the declaration's name span (or the declaration span when no name span exists for that category).
- `textDocument/references` returns the exact uses (and the declaration on request); `textDocument/documentHighlight` restricts them to the requested file.
- `textDocument/signatureHelp` returns the selected call's declared signature and active parameter.
- `textDocument/formatting` returns the compiler's canonical text as one whole-document edit.
- `workspace/symbol` returns the declarations of the compilation whose name contains the query, using the 3.17 resolve split when the client advertises it.
- `textDocument/rename` returns a `WorkspaceEdit` from `UseIndex`; unsupported categories are a request error.
- `$/cancelRequest` and a generation counter prevent stale responses.
- Malformed requests get `InvalidParams`; unknown files get an empty/null result.
- A panic is caught in the worker; the client receives an internal diagnostic, and the server stays alive.
- Threading: one worker owns `Project`; the async server only serializes messages and owns the transport.

## 11. Spans and rename

The F0a span work is additive and testable:

- parser tests assert exact identifier spans for fields, type segments, declaration names, parameters, pattern bindings and imports;
- resolver tests assert `Def.name_span` and `ImportBinding` spans;
- `ty::uses` tests assert the `UseIndex` (locals, parameters, types, fields and methods);
- pretty-print/idempotence tests remain unchanged.

The use index maps each `DefId` to `UseSite { node, span, exact, kind }`. For locals/parameters, `ExprKind::Path` spans are exact. For declarations, `Def.name_span` is exact. A `StructLit`/user-variant constructor site is marked `exact: false` and is not editable.


Rename rules:

- a local/parameter rename edits the declaration and every use whose resolved def matches;
- shadowing is handled by `DefId`, not by spelling;
- a symbol in the standard library or an external/generated namespace is refused;
- import aliases and cross-module edits are F3;
- an edit is all-or-nothing; if any use has no exact span, the request is refused.

## 12. `import c` and FFI

The analysis mirrors `tn check`:

- `collect_c_imports` runs on the pre-discovery ASTs;
- `build::cimport::generate_with_cache` translates in-process with `ffi-c`;
- cache key includes target, defines, include roots, language mode, tool identity, primary header and observed includes;
- `prune` is false;
- generated namespaces are recorded in `GenerationState`;
- a failure is a normal diagnostic, not a server error.

The LSP never calls clang or a build action. If a generated namespace is stale or missing, the diagnostic is the same one `tn check` reports. There is no separate "FFI mode" in v1.

## 13. VS Code extension

`editors/vscode` contains:

- `package.json` with the extension manifest and activation events;
- a TypeScript client using `vscode-languageclient/node`;
- `language-configuration.json` (brackets, comments, indentation);
- a TextMate grammar for syntax highlighting independent of the LSP;
- configuration for the server binary path (and optional arguments);
- commands for restarting the server and showing the output channel.

The extension does not bundle the server in v1; the binary is built from `tools/lsp` and located by configuration/workspace setting. Packaging a `.vsix` with a bundled binary is a later task.

## 14. Build and repository layout

- Root `Cargo.toml`: `exclude = ["tools"]`.
- `tools/Cargo.toml`: `[workspace] members = ["lsp", "dap"]` (dap may be absent initially), pinned external dependencies, own `Cargo.lock`.
- `tools/lsp/Cargo.toml`: path dependencies on `../../crates/analysis` and the crates it re-exports; `tower-lsp-server`, `tokio`, `serde`, `serde_json`, `lsp-types` pinned.
- `editors/vscode`: `npm`/`pnpm` project; no Cargo.

Manual build gate: root workspace `cargo build`, `cargo check --workspace --all-targets`, tests/corpus; `tools` workspace `cargo build` and `cargo test`; VS Code smoke.

## 15. Testing and gates

### Analysis

- Characterization: `analysis` diagnostics equal `tn check` for the corpus (full corpus in the manual gate; a representative subset in the fast test), excluding documented codegen/link-only diagnostics.
- Overlay: same text as disk produces identical diagnostics; different text wins; `didClose` falls back to disk.
- Package and single-file modes.
- FFI: generated namespace present/absent; `import c` diagnostics match `tn check`.
- Panic: injected panic in analysis; the next analysis succeeds and the generation state is consistent.
- Latency: frontend and semantic stages at 2k and 10k lines, with real-code fixtures.

### LSP

- In-memory duplex protocol tests: initialize, didOpen/didChange/didSave/didClose, diagnostics, hover, definition, rename, document symbols, semantic tokens, inlay hints, completion, cancellation, invalid params, unknown file, UTF-16 positions, CRLF.
- Rename: local/parameter, shadowing, unsupported field/type/import refusal, declaration/use coverage.
- F2: the outline's hierarchy/selection ranges (single file and a discovered module); token classification and per-line splitting; type hints only for unannotated `let`/`const`; completion's three contexts, shadowing/later-declaration exclusion, field-and-method member completion, keyword positions and the invalid-buffer fallback.
- Stale generation: an older response is not published.

### VS Code

- Manual smoke in the Extension Host: open a package and a single file, edit unsaved, see diagnostics, hover/goto, rename a local.
- Grammar/config smoke.

### Gates

Manual, per Phase 00 rev 4:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- `cargo nextest run --workspace --no-fail-fast` (or `cargo test --workspace`)
- `cargo run -q -p driver -- test tests`
- `tools`: `cargo build`, `cargo test`
- VS Code smoke
- The measurement record is updated with each F0b/F1 run; F2 records the query tests but adds no new latency measurement.

## 16. Phases

### F0a - Spans and use index (independent) - **landed 2026-11-21**

- Specification: CHANGELOG 2026-11-21; Phase 01 rev 23, Phase 02 rev 8, Phase 43 rev 17; status/index/roadmap synchronized.
- Code: `ExprKind::Field.name_span`, `TypeSegment.span`, declaration/param/pattern `name_span`s, `Def.name_span`, `ImportBinding` spans, `Resolution::uses`, `CheckResult::field_accesses`, `ty::uses::UseIndex`; parser/resolver/use-index tests.
- Gate: fmt, clippy `-D warnings`, nextest **1968/1968**, corpus **2249 passed 0 failed**.
- This work is useful to the compiler without the LSP (diagnostics, tooling, dumps).

### F0b - Extraction to `crates/analysis` (independent) - **landed for `tn check`, `tn build` and `tn run` 2026-11-23**

- **`crates/analysis`** is the compiler-side API (`Project`, `Frontend`, `Semantic`, `AnalysisOptions`, `Overlay`, `Hover`). It runs package/build-graph evaluation, the in-process `import c` pre-discovery stage (`prune = false`), module discovery, resolution, the type check (including the global-allocator rule), HIR, MIR and the semantic analyses. It has **no** `codegen-*`, `link` or `driver` dependency. The global-allocator rule moved from the driver to `analysis`; the driver re-exports it.
- **Staged diagnostics:** `Project::analyze_frontend` returns the syntax/resolution/type-check diagnostics and the query data; `Frontend::analyze_semantics` runs HIR/MIR/analyses; `Project::analyze` runs both behind `catch_unwind` and returns `AnalysisPanic` instead of unwinding the worker.
- **Overlay:** a path-keyed `Overlay` replaces the text of existing `.tn` files; the root input is taken directly from the buffer, so an unsaved buffer works. `package.tn.json`/`build.tn` stay disk-based. Untitled new files are virtual inputs (rev 53).
- **Queries:** `def_at`, `type_at`, `hover`, `declaration_span`, `references` (from `UseIndex`), plus `declared_type` for a future hover. No textual search.
- **Driver adoption (strangler):** `tn check`, `tn build` and `tn run` route their ordinary path
  through `analysis::Project`; build-action execution, codegen and linking stay in the driver. The
  build/run path shares the driver's persisted `GenerationState` (a generated namespace restores
  across builds), applies the native-test text filter to every loaded source, and uses the shared
  LLVM `emit_llvm_and_link`/`E5101`/link-symbol/header-note helpers. A `build.tn` target/action graph
  (the driver executes the actions first), public ABI, `--shared`, `--emit-abi`/ABI baseline and
  command-line/C link inputs use this path; the manifest/baseline helper reads the checked tables.
  `--keep-native-tests`, the frozen C backend, `tn lint trusted`, an unknown lint and the dump/explain
  surfaces keep the old pipeline; `--trusted-report` (check, build and run) and `tn lint context` read
  the analysis result through the shared `print_trusted`/`report_context_uses` helpers.
- **Characterization:** `crates/driver/tests/analysis_parity.rs` compares the analysis error codes with the real `tn check` on front-end, access, move, strict-memory and global-allocator fixtures; the full corpus (`tn test tests`, 2249 fixtures) passes with `tn check` routed through the analysis. Overlay cases (same text, different text) are covered by the analysis tests.
- **Latency (manual example, release, simple bodies):** 12,001 lines / 2,000 functions: front end **77.4 ms**, full analysis **201.6 ms** (`cargo run -p analysis --release --example latency`). This is a lower bound, not a target guarantee.
- **Remaining after F0b:** the `--keep-native-tests` mode, the frozen C backend, `tn lint trusted`, an
  unknown lint and the dump/explain surfaces still run the old pipeline; the ABI manifest/baseline and
  `--trusted-report` (check, build and run)/`tn lint context` are shared. A
  struct-literal field initializer was closed by F3/W12. The analysis `GenerationState` is shared but
  remains an in-memory value that the driver persists in `session.json`. Gate: full compiler gates;
  no LSP change.

### F1 â€” LSP v1 - **landed 2026-11-21**

- Specification: Phase 56 rev 1 (adopted 2026-11-21); Phase 29 rev 7 points Â§5.2 at it, closing T22.
- Code: `tools/lsp` (`typednative-lsp`) with the tower-lsp-server adapter, the single analysis worker, staged front-end/semantic publication, overlay, UTF-16 positions, diagnostics, hover (documentation and shared nominal-aware text from rev 14), goto-definition and rename of locals/parameters; `editors/vscode` with the client, TextMate grammar, language configuration and the restart/show-output commands.
- Compiler support: `Frontend::source_id`, `analysis::normalize_path`, `Overlay::get`, `SourceMap::files` and `SourceFile::line_start` (additive; no language rule).
- Tests: `tools/lsp/tests/{position,session,protocol,stdio}.rs` (12 tests: UTF-16, overlay, staged diagnostics, stale generation, hover/definition/rename, refusals, in-memory protocol, real binary over stdio). Negative controls: a false hover capability and a field rename accepted each failed the corresponding test and were reverted.
- Gate: `tools` fmt/clippy/test green; `npm install && npm run compile` green; the compiler gates and corpus are in the `AGENTS.md` record. Remaining: the manual VS Code Extension Host smoke; a forced analysis panic and a dedicated cancellation test are partial (the wrapper unit test and the protocol layer's `$/cancelRequest` cover them).
- The F1 measurement (`tools/lsp/examples/latency.rs`, release, 12,001 lines / 2,000 functions, simple bodies): front end **51.0 ms**, semantic stage **101.3 ms** (~152 ms front+semantic). The F0b `Project::analyze` 201.6 ms included a second front end; the LSP session runs each stage once. The stdio protocol test completes initialize and diagnostics for the small fixture in ~0.03 s; the transport hop is not separately measured.

### F2 â€” Completion and structural navigation - **landed 2026-11-21**

- Specification: **Phase 56 rev 2** (adopted 2026-11-21); Phase 29 rev 8 points its whole Â§5.2 at Phase 56.
- Code: `Frontend::{document_symbols, semantic_tokens, inlay_hints, completion, completion_with_text}` in `crates/analysis` (`symbols.rs`, `tokens.rs`, `inlay.rs`, `completion.rs`); `tools/lsp` advertises `documentSymbolProvider`, `semanticTokensProvider` (fixed legend, full only), `inlayHintProvider` and `completionProvider` (`.` trigger) and maps the results.
- **Document symbols** come from `flat_ast`, filtered by `span.src`; selection is the exact `name_span` (the `extension` keyword for an anonymous block; the target type for an `implements` block). `TypeAliasDecl.name_span` was added by Phase 01 rev 24.
- **Semantic tokens** are lexer tokens colored by `Def::name_span`, exact `Resolution::uses`, `field_accesses` and `ImportBinding.local_name_span`; an unresolved identifier is skipped, a non-exact use is skipped, a multi-line token is split per line and punctuation is limited to the operator set. The legend is `namespace, type, class, enum, interface, struct, typeParameter, parameter, variable, property, function, method, enumMember, keyword, comment, string, number, operator, decorator`.
- **Inlay hints** show `: T` for an unannotated `let`/`const` at the end of the name, from the checker's recorded binding type; annotated, destructured, `for`, parallel and open-typed bindings are omitted, as are closure/block-expression bodies (deferred).
- **Completion** returns locals/parameters/type parameters of the enclosing function before the cursor (nearest declaration wins), the file's module declarations, imported names, the prelude, fields and methods after `.` on a known receiver, module members after a module import/alias (rev 13, F10), and keywords at a line start. Member methods are table-derived: a struct/class offers its inherent and `implements` methods, inherited class methods, unoverridden interface defaults and the extensions active at the completed source; an interface offers its contract methods (own and supers) and active interface extensions; a type parameter offers its bounds' contract methods; a primitive offers its `implements`/active-extension methods; `string`/`Slice`/`[T]`/`[T; N]` offer the builtin methods (`len`, `is_empty`, `clone`, `tail` as applicable). Associated functions and inactive extension packs are not offered. The field/local detail uses the shared nominal-aware type text (rev 14). Scope is lexical/approximate; snippets and auto-import are deferred. While the buffer does not parse, the last coherent front end answers and the cursor context comes from the current buffer; hover/definition/rename/symbols/tokens/hints answer empty for that generation.
- Tests: `crates/analysis/tests/{symbols,tokens,inlay,completion}.rs` (10); `tools/lsp/tests/{session,protocol}.rs` (document symbols, semantic tokens, inlay hints, completion + fallback; 9 new: 5 session + 4 protocol, `tools` total 24). Negative controls: a false `documentSymbolProvider`, `Struct` colored as a variable, an annotated `let` hinted, a missing overlay fallback, and an ignored declaration offset for a shadowed local each failed the corresponding test and were reverted.
- Gate: root fmt/clippy/nextest/corpus and `tools` fmt/clippy/test green; no language, diagnostic or codegen rule changed.

### F3 â€” Broad rename and code actions - **landed 2026-11-21**

- Specification: **Phase 56 rev 3/rev 4**, with **Phase 01 rev 25** (exact member spans) and
  **Phase 02 rev 9** (`UseSite.via_alias` and the exact member uses). Implementation: W12-W14.
- **Rename categories:** fields, struct/class/enum/interface/distinct types, enum variants, free
  functions, consts, globals, generic parameters, local statics and import aliases. Rev 11 adds a
  plain method, a module-local `type` alias and an `overload` group/member; rev 12 follows an
  interface/virtual slot across its component (F9).
  Predicates, build inputs, builtins, `extern(...)`
  functions, `@repr`/`@symbol` ABI names and the root `main` are refused; a declaration or use outside the root package (stdlib,
  dependency, generated) and a non-exact use refuse the whole all-or-nothing edit.
- **Edit set:** the declaration's exact `name_span`, every exact `UseSite`, and the import path
  segments that name the declaration. A declaration rename leaves an explicit alias and its
  `via_alias` uses untouched; an alias rename edits the alias and the uses bound through it. No
  textual search.
- **Cross-module:** the modules of the root package are edited in one `WorkspaceEdit.changes`; a
  single-file build edits its root file. `prepareRename` is advertised (rev 5) and reports the
  identifier range/current text; `rename` remains authoritative.
- **Code actions:** the server advertises `codeActionProvider` (QuickFix, no resolve) and derives six
  single-file fixes from its own diagnostics: import a missing name and qualify it with an
  already-imported module (E0201), add the `write` mark (W1101), remove the leading dot of a
  compiler-known optional/Result pattern (E4614), discard a `Result` explicitly (W0302), and replace
  an unknown attribute with the compiler's suggestion (W3201). Ambiguous import/qualify candidates
  give one action per module and none preferred. No diagnostic schema or code changes.
- **As built:** `crates/analysis/src/rename.rs` (`rename_plan`, `prepare_rename`, `RenamePlan`,
  `RenameRefusal`, `RenameTarget`) and
  `actions.rs` (`code_actions`, `CodeActionCandidate`) own the planning; `tools/lsp` maps the plans
  to `WorkspaceEdit`/`CodeAction`. `prepare_rename` shares the target resolution with `rename_plan`
  (rev 5), so prepare accepts exactly the positions rename accepts. `Frontend` keeps an action-only
  context after a resolve error so
  an unresolved name still offers the import/qualify fix, while the interactive queries keep the
  last coherent front end. `ty::check::attribute_near_miss` is public so W3201 reuses the warning's
  suggestion. `Resolution::explicit_aliases`/`import_targets` make alias uses and import-path edits
  non-textual. A struct pattern stays unindexed (it is not checked or lowered in v1).
- **Tests:** T56.8.20-T56.8.31: parser `member_name_spans_are_exact`, ty
  `literal_and_pattern_members_are_exact_uses`, 19 rename tests and 7 action tests in
  `crates/analysis/tests/`, and the session/protocol cases (30 `tools` tests total). The F2 token test
  now expects the newly indexed struct-literal field initializer as a property token.
- **Gate:** compiler fmt/clippy/nextest/corpus for F3a, `tools` fmt/clippy/test for F3b/F3c, and
  `check_status.py`. No language, diagnostic-code or codegen change.

### F4 â€” References and document highlights - **landed 2026-11-22**

- Specification: **Phase 56 rev 7** (Section 5.16, D22, T56.8.33-T56.8.34, W18), extended by
  **rev 15** (D30, T56.8.43, W26). No compiler change: both queries project the existing use index.
- **References:** `Frontend::def_at` at the position, then every recorded `UseSite` in a real source
  file, plus the declaration (`Def::name_span`) only when `context.includeDeclaration` is true. An
  exact use is at its identifier span; a coarse use is at its enclosing node's span, and the exact
  record wins when one node has both (rev 15). Sorted by path and start position, deduplicated. An
  alias-bound use is included because it names the same definition; a synthetic/generated source
  (stdlib included) is omitted.
- **Document highlights:** the same resolution restricted to the requested file: the declaration
  when its `name_span` is there and every exact or coarse use in that file, sorted by byte offset and
  deduplicated. The declaration is `Text`; a value/field/storage use is `Write` when its node is a
  plain or compound assignment target and `Read` otherwise; a method/type/variant/const use is
  `Text` (rev 15).
- **As built:** `Session::references`/`document_highlights` in `tools/lsp/src/session.rs` over
  `Frontend::reference_spans`/`document_highlights` and the AST assignment-target set in
  `crates/analysis/src/highlight.rs` (rev 15); the worker gains two generation-gated requests;
  `server.rs` advertises `referencesProvider` and `documentHighlightProvider` and maps
  `Location[]`/`DocumentHighlight[]`.
- **Tests:** `references_and_highlights_follow_the_recorded_uses` and
  `references_cross_files_and_highlights_stay_in_the_requested_file` (session), plus
  `references_and_document_highlights_over_the_protocol` and the capability assertions (protocol);
  rev 15 adds the local/field access-mode cases, the exact-over-coarse case, the coarse `best_uses`
  units and `document_highlights_classify_a_read_and_a_write` over the protocol.
  Negative controls: ignoring `includeDeclaration`, dropping the same-file filter, filtering only
  exact uses and forcing every highlight to `Text` each failed the corresponding test and were
  reverted.
- **Gate:** `tools` fmt/clippy/test green; no compiler source changed.

### F5 â€” Signature help - **landed 2026-11-22**

- Specification: **Phase 56 rev 8** (Section 5.17, D23, T56.8.35, W19).
- **Call selection:** the innermost call whose span contains the position, only strictly between its
  parentheses. The declaration is the checker's selected target: `method_calls`, the UFCS tier-3
  rewrite's free function, the selected `call_targets` overload member, or the callee path's
  definition.
- **Label:** `function <name>(<parameter>, ...): <return>`; each parameter is
  `<access><name>: <type>` with only `write`/`move` spelled. The analysis layer names nominal types
  from the definition table (the checker's `TyCtx::display` names only their kind) and recurses
  through the common wrappers; a generic call shows its declared types.
- **Receiver and active parameter:** a method's receiver is omitted (a UFCS/qualified-extension
  receiver is the first argument); `activeParameter` counts the explicit arguments ending before the
  position, clamped to the declared list. The answer lists the candidate signatures of the selected
  overload group in declaration order and `activeSignature` marks the selected member (rev 14); a
  non-overload call has one signature. Per-signature documentation is deferred.
- **As built:** `crates/analysis/src/signature.rs` (`Frontend::signature_help`, the AST call walk,
  the parentheses window, the selected declaration, the overload candidate list and the shared
  nominal-aware type text from `typetext.rs`);
  `tools/lsp/src/{protocol,session,worker,server}.rs` for the capability, request and mapping.
- **Tests:** 7 analysis cases (`free/active index`, method, associated function, nested call, generic
  declaration, UFCS, overload candidates), 1 session and 1 protocol case plus the capability
  assertions (the overload candidate list is also covered over the protocol). Negative controls:
  first-containing-call selection, no parentheses window and no receiver offset each failed the
  expected test and were reverted.
- **Gate:** root fmt/clippy/nextest and `tools` gates green (the single nextest failure is the known
  host timeout).

### F6 â€” Formatting - **landed 2026-11-22**

- Specification: **Phase 56 rev 9** (Section 5.18, D24, T56.8.36, W20).
- **Shared formatter:** `analysis::format_source` runs `parser::parse`, turns the lexer's trivia
  into `pretty::Comment`s and calls `pretty::format_crate` - the same sequence `tn fmt` uses. The
  editor and the command line therefore cannot disagree, and every comment and `//@`/`//~` directive
  survives.
- **Query:** the buffer text (the unsaved overlay when present, otherwise the file) is formatted and
  returned as one `TextEdit` over the whole document; an already-canonical text yields no edit. A
  parse error returns no edit (the published diagnostics explain why). Range formatting is not
  advertised, and `FormattingOptions` is not consulted.
- **As built:** `crates/analysis/src/format.rs` plus the `pretty` dependency in `crates/analysis`;
  `Session::formatting`, the worker request and the `documentFormattingProvider` capability.
- **Tests:** 2 analysis cases (canonical/comment/idempotence and syntax error), 1 session case (the
  overlay is formatted, idempotence, broken buffer) and 1 protocol case plus the capability
  assertion. Negative controls: formatting the disk text instead of the overlay and dropping the
  parse-error guard each failed the expected test and were reverted.
- **Gate:** root fmt/clippy/nextest and `tools` gates green (the single nextest failure is the known
  host timeout).

### F7 â€” Workspace symbols - **landed 2026-11-22**

- Specification: **Phase 56 rev 10** (Section 5.19, D25, T56.8.37, W21).
- **Projection:** `Frontend::workspace_symbols` flattens `document_symbols` over every real source
  file and keeps the declarations whose name contains the query case-insensitively (an empty query
  returns all), sorted by path and position. Each answer carries the name, the document-symbol kind,
  the exact identifier range and the nearest parent as the container. No second index and no fuzzy
  ranking; synthetic and generated sources are absent.
- **As built:** the analysis query in `crates/analysis/src/symbols.rs`;
  `Session::workspace_symbols` maps spans to real paths and sorts; the worker request and the
  `workspaceSymbolProvider` capability (with `resolveProvider: true` and the 3.17 split).
- **Tests:** 1 analysis case (cross-module filter, container, empty query), 1 session and 1 protocol
  case plus the capability assertion. Negative controls: dropping the name filter and dropping the
  parent name each failed the expected test and were reverted.
- **Gate:** root fmt/clippy/nextest and `tools` gates green (the single nextest failure is the known
  host timeout).

### F8 â€” Method, type-alias and overload rename - **landed 2026-11-22**

- Specification: **Phase 56 rev 11** (Section 5.8, D26, T56.8.38, W22). It completes the F3
  deferral; no compiler API, language rule or diagnostic code changes.
- **Methods:** a plain inherent, extension or associated method renames like a free function. At
  rev 11 a method that fills an interface/virtual slot was refused; **rev 12 follows the whole slot
  instead (F9).** At a required interface method's declaration the target is the method, not the
  synthetic `Self` generic parameter that shares its name span.
- **`type` aliases:** an alias is not a `Def` (Phase 03 rev 31). The declaration comes from the
  AST's `TypeAliasDecl.name_span` and the uses from `Resolution::type_alias_uses` in the alias's own
  source; a same-name alias of another module is a different alias and is not edited.
- **Overloads:** a group rename edits the group declaration and its calls. A member rename edits the
  member declaration, its direct calls and the member identifier of every `overload` declaration
  whose resolved group (`Resolution::overload_groups`) contains the member; a call that spells the
  group is not a use of the member.
- **As built (rev 11):** `rename_def_at`, `type_alias_spans`/`collect_type_aliases`,
  `overload_member_spans` and `method_is_slot_connected` in `crates/analysis/src/rename.rs`;
  rev 12 replaces the slot check with `slot_members` (F9). `prepareRename` shares the same
  resolution and refusals.
- **Tests (rev 11):** 23 analysis rename cases (module-local alias, cross-module method, overload
  group/member, the slot-connected refusals superseded by the positive rev 12 cases) and 1 session
  case. Negative controls: the method-over-`Self` preference, the overload member spans and the
  same-source alias filter were each dropped and failed the expected test, then restored.
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F9 â€” Rename across an interface/virtual slot - **landed 2026-11-22**

- Specification: **Phase 56 rev 12** (Section 5.8, D27, T56.8.39, W23).
- **Component:** a method rename follows the transitive closure of the selected method; the
  same-name contract/default methods of its interface and the super-interfaces; every type method
  that implements one of those interfaces (directly, through a base class or through a
  sub-interface); every interface such a method fills (one method can implement several same-name
  interfaces); and the methods filling the same class vtable slot (`virtual`, `override` and the
  inheriting entries). A plain method is alone.
- **Calls:** a dynamic call through an interface value, a `T: I` bound or a default method is
  recorded as an exact use of the contract/default declaration (`method_use_defs` in `ty`), so its
  call site is edited. A concrete call is an exact use of the concrete method.
- **Boundary:** the component is all-or-nothing. A declaration or use outside the root package (a
  standard-library or dependency interface, e.g. `ops.Drop`, or a generated source) refuses the
  request. Two unrelated same-name interfaces are renamed together when one implementer method fills
  both, because splitting them would break conformance.
- **As built:** `slot_members`, `add_interface_slot`, `implemented_interfaces`, `interface_declares`
  and `virtual_slot_members` in `crates/analysis/src/rename.rs`, over `interfaces`, `impls`,
  `interface_closure`, `virtual_defs`, `vtable_slot` and `vtable_entries`.
- **Tests:** 28 analysis rename cases (contract/implementer/virtual chain, virtual-only chain,
  default method, cross-module slot, two interfaces joined by one implementer, stdlib-slot refusal)
  and 1 session case (a slot renamed from its contract, implementation and call). Negative controls:
  dropping the `method_use_defs` fallback missed the interface-value calls; returning no vtable-slot
  members missed the base/override declarations; both reverted.
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F10 â€” Module-member completion - **landed 2026-11-22**

- Specification: **Phase 56 rev 13** (Section 5.14.1, D28, T56.8.40, W24).
- **Projection:** when the receiver before a `.` has no value type, `Frontend::completion` resolves
  the receiver name as a module: an import binding whose whole path names a module, or a
  single-segment root module path already loaded. The candidates are the module's `ExportMap`
  entries in `ModuleGraph`, with the declaration's kind; a named-declaration import is not a module
  namespace, and a local value with the same name wins because `type_at` is tried first.
- **Boundary:** only exported declarations are offered; a multi-segment fully-qualified path
  (`a.b.`) is not parsed backwards; the member list is name-sorted with the normal rank and the
  replacement range is the typed prefix after the dot.
- **As built:** `module_member_candidates` in `crates/analysis/src/completion.rs` (the import/path
  lookup and the export projection).
- **Tests:** 2 analysis cases (import/alias/named import; a local shadow) and 1 session case.
  Negative controls: removing the `ExportMap` projection returned an empty list; trying the module
  before `type_at` offered module members for a shadowing local value; both reverted.
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F11 â€” Hover documentation, shared type text and overload candidates - **landed 2026-11-22**

- Specification: **Phase 56 rev 14** (Sections 5.6, 5.13, 5.14.2 and 5.17; D29; T56.8.41-T56.8.42;
  W25).
- **Hover documentation:** the contiguous `//` line-comment block immediately above the resolved
  declaration, markers stripped; an attribute line is skipped; a blank line, a `//@`/`//~`
  directive, a block comment or a code line ends the block. A position with only a type (no
  definition) has none.
- **Shared type text:** `crates/analysis/src/typetext.rs` names a nominal type from the definition
  table and recurses through the common wrappers; hover, completion details, inlay hints and
  signature help use it, so a `Point` is never displayed as `struct`.
- **Overload candidates:** signature help lists every member of the selected overload group
  (`Resolution::overload_groups`) in declaration order and sets `activeSignature` to the member the
  checker selected; a non-overload call has one signature. The selected label/parameter pair is
  retained for clients that read one.
- **As built:** `documentation` in `query.rs`, the `typetext` module, `overload_members` and the
  candidate list in `signature.rs`; the LSP protocol carries a candidate list.
- **Tests:** 2 hover analysis cases, a nominal completion detail, a nominal inlay hint, the overload
  candidates in the signature test, 1 session hover case and 1 protocol overload case. Negative
  controls: removing the documentation extraction left hover without docs; using `TyCtx::display` in
  hover showed `struct` instead of `Point`; returning only the selected member dropped the
  candidates; all reverted.
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F12 â€” Coarse references and access-mode highlights - **landed 2026-11-22**

- Specification: **Phase 56 rev 15** (Section 5.16, D30, T56.8.43, W26).
- **References:** every recorded use is kept; an exact use keeps its identifier span, a coarse use
  is reported at its enclosing node's span, and one node contributes one location (the exact record
  wins when both exist). Synthetic/generated sources stay out.
- **Highlights:** the same set in the requested file. The declaration and a method/type/variant/const
  use are `Text`; a value/field/storage use is `Write` when its node is a plain or compound
  assignment target and `Read` otherwise. The assignment-target set is an AST walk; no compiler
  analysis changes.
- **As built:** `crates/analysis/src/highlight.rs` (`HighlightKind`, `Highlight`,
  `Frontend::reference_spans`, `Frontend::document_highlights`, `best_uses`, `write_nodes`) and the
  session/protocol mapping.
- **Tests:** 3 analysis cases (local read/write, field read/write, exact over coarse), 2 private
  `best_uses` units (a coarse-only use and exact-over-coarse) and 1 protocol read/write case.
  Negative controls: filtering only exact uses dropped the coarse unit result; forcing every
  highlight to `Text` failed the read/write classification; both reverted.
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F13 â€” Parameter/call-site and `for`/`match` inlay hints - **landed 2026-11-22**

- Specification: **Phase 56 rev 16** (Section 5.13, D31, T56.8.44, W27).
- **Hints:** three kinds. An unannotated `let`/`const` keeps its inferred type at the end of the
  name. A call argument gets `<parameter>: ` at its first byte when the checker selected the
  declaration and `fn_param_defs` names the parameter (the receiver is not an explicit argument; a
  self-naming argument is skipped). A non-destructuring `for` binding and each `match`/`if let`/
  `while let` pattern binding get `": <type>"` at the end of the name.
- **Data:** the checker records the `for` element/index type at the `for` statement node and each
  pattern binding's type at its pattern node (`CheckResult::types`). No language rule, diagnostic,
  codegen or link step changes.
- **As built:** `crates/analysis/src/inlay.rs` (`InlayKind::Parameter`, the expression walker,
  `collect_parameter_hints`, `collect_pat`, `type_hint`), the checker recordings in
  `crates/ty/src/check/{stmt,pattern}.rs`, and the `InlayHintKind::Parameter` mapping.
- **Tests:** 3 new analysis cases (a `for`/`match`/`if let` binding, call arguments with a method
  receiver, the self-naming suppression) plus the unannotated-`let` case updated for the `for` hint,
  and the protocol case asserting both `Type` and `Parameter` hints. Negative controls: removing the
  recorded `for`/pattern types dropped those hints, and removing the self-naming check offered the
  argument hint; both reverted.
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F14 â€” Fuzzy/camel-case workspace-symbol ranking - **landed 2026-11-22**

- Specification: **Phase 56 rev 17** (Section 5.19, D25, T56.8.45, W28).
- **Matching:** the query is a case-insensitive fuzzy match over the outline name; an exact name,
  a prefix, a run or abbreviation at a word boundary (first character, after `_`, or a camel-case
  hump), a substring and a gap-tolerant subsequence rank in that order. An absent or out-of-order
  query character matches nothing, and an empty query keeps every declaration in path/position
  order.
- **Tie-breaks:** fewer skipped characters, then a shorter name, then path and position.
- **As built:** `crates/analysis/src/symbols.rs` (`match_score`, `subsequence_gaps`,
  `word_start_gaps`, `is_word_start`, the scored sort) and `tools/lsp/src/session.rs` preserving the
  ranked order instead of re-sorting by path.
- **Tests:** 3 `symbols` units, 1 analysis integration case, 1 session case and the extended
  protocol case (`wid` and `mw`). Negative controls: the old substring filter dropped the
  abbreviation match, and the session's path sort inverted the `mw` order; both reverted.
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F15 â€” Outside-root rename opt-in and shared-implementer split - **landed 2026-11-22**

- Specification: **Phase 56 rev 18** (Sections 5.8.3/5.8.5/5.8.7, D32, T56.8.46-T56.8.47, W29).
- **Two opt-ins:** `initializationOptions.renameOutsideRootPackage` and
  `renameSplitSharedImplementers` (the VS Code settings `typednative.rename.outsideRootPackage` and
  `typednative.rename.splitSharedImplementers`), both default off. They are read at `initialize` into
  the `AnalysisOptions` booleans of the same name; a later change needs a server restart.
- **Outside root:** the root-package checks in `rename.rs` are skipped; the edit set may span the
  root and dependency files. `build_plan` still refuses a span with no real source path, so a
  synthetic/generated source (the embedded standard library) is refused.
- **Split:** when the selected interface's component contains unrelated same-name interfaces, the
  selected interface and its related hierarchy are renamed; an implementer that also fills an
  unrelated interface is duplicated (the original text plus a copy with the new declaration name,
  replacing the whole AST declaration). Selecting the shared implementer itself, a virtual shared
  implementer and a recursive one are refused; `prepareRename` shares the ambiguity refusal.
- **As built:** `AnalysisOptions` fields; `split_selection`, `split_plan`, `duplicate_method`,
  `method_decl_span` and the `span_in_root_package`/`declaration_in_root_package` bypass in
  `crates/analysis/src/rename.rs`; `RenameEdit.text` (a whole-declaration replacement is a split
  edit); `Request::Configure`/`Session::configure_rename`/the `initialize` option parsing; the VS
  Code settings and `initializationOptions`.
- **Tests:** the analysis cases `an_outside_root_rename_is_opt_in` and
  `a_shared_implementer_splits_when_the_option_is_on` (the latter applies the plan and re-checks the
  edited source), the session cases for the two configured behaviors and the protocol case for the
  `initializationOptions`; the defaults are pinned by the existing refusal/join tests.
- **Gate:** root fmt/clippy/nextest, `tools` fmt/clippy/test and `npm run compile` green (the single
  nextest failure is the known host timeout).

### F16 â€” Range formatting and `FormattingOptions` - **landed 2026-11-22**

- Specification: **Phase 56 rev 19** (Section 5.18, D33, T56.8.48-T56.8.49, W30).
- **Range:** a range request formats the whole buffer with the compiler formatter, computes a
  line-level LCS diff and returns only the hunks whose original span intersects the range; a hunk is
  returned whole. A canonical range yields nothing; a file the parser rejects yields nothing.
- **Options:** `FormatOptions` defaults are the canonical style (`tn fmt` byte-for-byte).
  `insertSpaces`/`tabSize` regroup each whole 4-space indentation level; `insertFinalNewline` and
  `trimFinalNewlines` adjust the end; `trimTrailingWhitespace = false` cannot restore removed
  whitespace; alignment not a multiple of four is untouched.
- **As built:** `crates/analysis/src/format.rs` (`FormatOptions`, `format_source_with_options`,
  `regroup_indentation`); `tools/lsp/src/session.rs` (`formatting_with`, `line_hunks`,
  `line_starts`); the worker carries `range`/`options`, the server advertises
  `documentRangeFormattingProvider` and maps `FormattingOptions`.
- **Tests:** 2 analysis cases (default equals canonical; tabs/2 spaces/no final newline and the
  trailing-whitespace boundary), 1 session case (the range hunk and the options) and the extended
  protocol case (`rangeFormatting`, `insertSpaces = false`).
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F17 â€” Pull diagnostics - **landed 2026-11-22**

- Specification: **Phase 56 rev 20** (Section 5.5, D34, T56.8.50, W31).
- **Contract:** `diagnosticProvider` is advertised (`identifier = "typednative"`,
  `interFileDependencies = true`, `workspaceDiagnostics = true`). `textDocument/diagnostic` returns
  the pushed items in a `full` report whose `resultId` is the analysis generation; the same
  `previousResultId` is answered `unchanged`. `workspace/diagnostic` lists every analyzed file, with
  `unchanged` entries when the client carries the generation; an unknown file is an empty `full`
  report. Push remains and pull recomputes nothing.
- **As built:** `State` stores the latest `files`/`diagnostic_generation` in `publish`;
  `server.rs` advertises the capability and implements `diagnostic`/`workspace_diagnostic`.
- **Tests:** the protocol case `pull_diagnostics_answer_documents_and_the_workspace` (full,
  `unchanged`, workspace) plus the capability assertions.
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F18 â€” Call hierarchy - **landed 2026-11-22**

- Specification: **Phase 56 rev 21** (Section 5.20, D35, T56.8.51, W32).
- **Items:** a function/method declaration yields one item (`Function`/`Method`, the whole
  declaration and the identifier selection); the `data` field carries the definition key.
- **Edges:** the call expressions whose checker-selected target is the definition. The target is the
  same selection signature help uses, including a dynamic interface/bound/default call's contract
  declaration (`CheckResult::method_use_defs`); a builtin, a function value or a target with no
  declaration is omitted. One entry per caller/callee with the call spans as `fromRanges`.
- **As built:** `crates/analysis/src/hierarchy.rs` (`CallHierarchyEntry`, `CallConnection`,
  `prepare_call_hierarchy`, `incoming_calls`, `outgoing_calls` over the existing call walk);
  `CheckResult::method_use_defs`; `tools/lsp` protocol types, session mapping, worker requests,
  `callHierarchyProvider` and the three handlers.
- **Tests:** 2 analysis cases (free functions and a contract with a dynamic call), 1 session case and
  1 protocol case; the negative controls are a non-function position and an unknown definition key.
- **Rev 58 (landed 2026-11-23):** the owned `CallHierarchyIndex` (`build`, `entry_at`,
  `entries_for`, `incoming`, `outgoing`) and the session's one-index-per-generation cache. The
  direct `Frontend` queries build a temporary index, so their behavior is unchanged. A test seam
  counts the builds; the protocol test proves repeated queries reuse one index. Specification:
  Phase 56 rev 58, Section 5.20.3, D51 (superseding D35), T56.8.115, W73.
- **Gate:** root fmt/clippy/nextest and `tools` fmt/clippy/test green (the single nextest failure is
  the known host timeout).

### F19 â€” Packaged `.vsix` with a bundled server - **landed 2026-11-22**

- Specification: **Phase 56 rev 22** (Section 5.21, D36, T56.8.52, W33).
- **Packaging:** `npm run package` compiles the client, copies the release server into
  `server/<platform>-<arch>/` (from `TYPEDNATIVE_LSP`, else `tools/target/release/`, then
  `tools/target/debug/`), runs `vsce package --allow-missing-repository --skip-license` and
  verifies the archive. A missing binary fails the step.
- **Dependencies (rev 24):** `tsc` leaves `require("vscode-languageclient/node")`, so the package
  carries the production `node_modules` entries; `scripts/verify-package.mjs` fails when the
  compiled client, that dependency or the platform server is missing. The first packaging (rev 22)
  used `--no-dependencies` and an installed `.vsix` threw `Cannot find module` before `activate`,
  which left every command unregistered.
- **Lookup:** the extension prefers the bundled binary only when `typednative.server.path` is the
  default; a configured path wins and `PATH` is the fallback. One package carries one platform's
  server; no binary or `.vsix` is committed.
- **As built:** `editors/vscode/scripts/package-server.mjs`, the `package` script,
  `.vscodeignore`, the `bundledServer` lookup in `extension.ts` and the README package section.
- **Verification:** `npm run compile` and `npm run package` produced
  `typednative-0.1.0.vsix` (rev 24: 325 files, 4.64 MB) with the compiled client,
  `node_modules/vscode-languageclient` and `server/win32-x64/typednative-lsp.exe`; the extracted
  archive resolves `vscode-languageclient/node`.
- **Gate:** the packaging run and the `tools`/root gates (the single nextest failure is the known
  host timeout).

### F20 â€” Multi-root workspaces - **landed 2026-11-22**

- Specification: **Phase 56 rev 23** (Section 5.22, D37, T56.8.53, W34).
- **Registration:** the server advertises workspace folders with change notifications; at
  `initialize` every folder is registered with its project input (standard entry points, else the
  single `.tn` file).
- **Active project:** opening/editing/saving a file under another folder switches the analyzed
  input before the analysis; the new analysis replaces the previous diagnostics. Removing the
  active folder falls back to the first remaining; an added folder gets its input. One project is
  analyzed at a time; simultaneous per-folder compilations are deferred.
- **As built:** `workspace_roots`, `project_input`, `folder_for`, `switch_to_folder` and the
  `roots`/`folder_inputs`/`active_root` state in `tools/lsp/src/server.rs`; the workspace-folders
  capability and `did_change_workspace_folders`.
- **Tests:** the protocol case `a_multi_root_workspace_switches_to_the_opened_folder` (two packages,
  the active symbols, the switch on opening the second, the fallback after removing the active
  folder).
- **Gate:** `tools` fmt/clippy/test green; no root-workspace code changed, so the rev 21 nextest
  run remains valid (the single failure is the known host timeout).

### F21 - Native members, type receivers and attributes - **landed 2026-11-22**

- Specification: **Phase 56 rev 25** (Sections 5.6/5.14, T56.8.55-T56.8.58, W36).
- **Member table:** `crates/analysis/src/members.rs` is the single description of the compiler-known
  surface: native value members (`string`, `Slice`/`[T]`, `[T; N]`, `TypeSet`, `Ptr`/`NonNull`/
  `AlignedPtr`, `Pinned`, `RawColumn`, `distinct`, a fieldless `@repr` enum, `Result.map_error`,
  `Atomic`, `Shared`), type-level members/properties/meta queries, and the 20 known attributes.
- **Receiver resolution:** `ast_walk.rs` finds the member/attribute name spans and the receiver
  expression; a plain `Path` resolving to a type and a `TypeRef` are both type receivers, while a
  local value that shadows the type wins.
- **Completion:** the value-member position appends the native table to the nominal methods; the
  type-receiver position offers the type members/properties, associated functions
  (`CompletionKind::Function`) and enum variants (`CompletionKind::EnumMember`); `@` offers the
  attributes (`CompletionKind::Attribute`).
- **Hover:** a member without a `Def` answers its signature and description; a type-level member and
  an attribute do the same. A builtin's placeholder span reports no declaration line/documentation; a
  parameter/local declaration reports its type from the tables, and a span tie prefers the innermost
  definition.
- **Tests:** `crates/analysis/tests/members.rs` (native value members, type receivers, attributes)
  and the hover case in `tests/frontend.rs`; negative controls: the `print` user-line without the span
  guard, the `i32.` global fallback before the numeric-literal fix, and the parameter hover without
  the declared type.
- **Gate:** analysis tests/fmt/clippy, `tools` tests/fmt/clippy, `check_status.py`.
- **Remaining:** fine extension applicability, E4305 visibility, substituted generic details,
  structural handles and a multi-segment module path (Section 11).

### F22 - Typed-expression coverage and editor fidelity - **landed 2026-11-22**

- Specification: **Phase 56 rev 28** (Sections 5.6/5.12/5.14, T56.8.63-T56.8.66, W39).
- **Expression index:** `FrontendData::expr_spans` collects every typed expression span; `type_at`
  reads it with `check.types`, so literals, operators, indexes, tuple elements, swizzles, range
  bounds and call results are typed and a chained receiver (`foo(x).`, `a[0].`, `v.xy.`) completes.
- **Type text:** `typetext` names nominal types recursively inside `Func`, `Range*`, `TypeSet`,
  `PackTuple`, `PackElement`, `Vector`, `Matrix`, `Simd` and `Mask`; `is_open` and `nominal_def`
  look through the same wrappers.
- **Members and builtins:** `members.rs` adds vector components/two-component swizzles, tuple
  elements and range `start`/`end`, and a `BUILTINS` table gives hover/completion a signature and a
  description for the prelude builtins.
- **Semantic tokens:** a contextual keyword token whose span is a resolved name uses the name's kind.
- **Client assets:** the TextMate grammar restricts `module-paths` to imports, removes `${}` from
  plain strings, balances nested template interpolation, drops the numeric suffix/`.5`/`++` forms the
  lexer does not accept; the language configuration adds block comments and `//` continuation.
- **Tests:** `crates/analysis/tests/coverage.rs` (expression hover/chained completion, type text),
  `members.rs` (builtins), `tokens.rs` (keyword/name precedence); negative controls: the typed
  expression hover was null, the closure text said `struct`, the field `read` was `keyword`.
- **Gate:** analysis tests/fmt/clippy, root `check`/fmt, `tools` tests, `check_status.py`.
- **Remaining:** stdlib go-to-definition, builtin signature help, the protocol extension features and
  the remaining completion contexts (Section 11).

### F23 - Import completion/hover and the active file - **landed 2026-11-22**

- Specification: **Phase 56 rev 29** (Sections 5.6/5.14/5.27, T56.8.67-T56.8.68, W40).
- **Import completion:** the import position offers the standard-library paths
  (`members::STDLIB_MODULES`), the modules the compilation loaded and every `.tn` under the root
  package's `src`; the typed path prefix filters full paths and the replacement range is the whole
  path after `import`.
- **Import hover:** `module core.cmp` (standard-library/imported-module description) or
  `import alloc.array.Array` (imported declaration).
- **Active file:** opening/editing a `.tn` file makes it the analysis input, so a module outside the
  entry point's import graph gets its own diagnostics; closing it falls back to the most recent open
  file, then the active folder's project input. The module graph is not re-scanned.
- **Tests:** `import_completion_and_hover_cover_module_paths`,
  `import_completion_offers_unimported_package_modules` (analysis) and
  `opening_a_module_outside_the_entry_point_analyzes_it` (protocol).
- **Gate:** analysis/tools fmt/clippy/test, `check_status.py`.
- **Remaining:** named-import export names after a complete module path, auto-import, and a virtual
  read-only standard-library document for go-to-definition.

### F24 - Diagnostic text parity over the corpus - **landed 2026-11-22**

- Specification: **Phase 56 rev 30** (Sections 5.3/5.5, T56.8.67-T56.8.70, W41-W42).
- **Notes:** `protocol::Related` carries the location and the compiler's note text; a spanned child
  note becomes a `relatedInformation` entry, a spanless one is appended to the message as
  `note[N0000]: ...`/`performance note[P1900]: ...`.
- **Worker stack:** the analysis worker runs on 256 MiB, the driver's compiler stack, so
  `tests/drop/deep_owned_chain.tn` (A16-03) is analyzed instead of aborting the server.
- **Corpus sweep:** `tools/lsp/tests/corpus.rs` compares the `Session` diagnostics with
  `Project::analyze` for every `tests/**/*.tn` fixture (severity, code, message and anchor);
  `crates/driver/tests/analysis_parity.rs` compares the analysis/`tn check` headers with the old
  compiler pipeline for the same corpus. The sweep found the E2603 cycle anchor depending on hash
  order; `check_inheritance` now starts in source order.
- **Remaining:** none for the diagnostic mapping; the coordinated related-document map is
  delivered in rev 55 (Section 5.5.9), the range-limited request in rev 56 (Section 5.5.10), and the
  diagnostic `codeDescription` target in rev 49 against `tn explain`.

### F25 - Named-import export completion - **landed 2026-11-22**

- Specification: **Phase 56 rev 31** (Section 5.14.6, T56.8.71, W43).
- **Module before the last dot:** `import alloc.array.` offers the module's exported declarations
  (`Array`, ...) with their kinds; the range is only the segment after the dot, so the label `Array`
  inserts into `import alloc.array.Array`.
- **Loaded or unloaded:** a loaded module answers from `ModuleGraph::ExportMap`; an unloaded module
  (a standard-library module or a package source outside the graph) is parsed on demand and offers
  its `export` declarations and `export import` re-exports. `internal` and module-local names are not
  offered; item-level `when`/`for type` bodies are scanned conservatively.
- **Fallback:** a trailing dot makes the buffer incoherent; the retained front end supplies the
  module graph and the current buffer supplies the text.
- **Tests:** five analysis completion cases, `import_completion_offers_an_export_in_a_broken_buffer`
  (session) and `import_completion_offers_an_export_after_the_dot` (protocol).
- **Remaining:** none; group imports, alias completion and auto-import landed in rev 32.

### F26 - The remaining completion contexts - **landed 2026-11-22**

- Specification: **Phase 56 rev 32** (Sections 5.14.2/5.14.6/5.14.7, T56.8.72-T56.8.80, W44-W45).
- **Imports:** group entries (`import a.{X, Y as Z}`: exports after `{`/`,`, alias after `as`),
  alias positions (`import m as |`, `import m.X as |`), and auto-import for an unresolved prefix
  with `additionalTextEdits` from loaded/root-package/standard-library modules.
- **Other positions:** struct/class literal fields, enum variants after `.`/`is` and in `match`
  arms, type-only candidates after `:`/`->`/`<...>`/`where`/`when`, `@repr(...)`/`@abi(...)`
  argument values, top-level `main`/`test` snippets, and the contextual keyword/modifier lists.
- **Protocol:** `Snippet`/`insertTextFormat`, `additionalTextEdits`, `completionItem/resolve`,
  triggers `.`, `@`, `:`, and multi-segment module members (`core.cmp.`).
- **Tests:** the analysis completion cases named in T56.8.72-T56.8.80 plus the protocol group and
  auto-import/snippet/resolve cases.

## 17. Risks, limits and open items

- **Measurement is a lower bound.** The 480 ms at 10k lines came from simple bodies. Real code with generics/collections may be slower. The F0b release example measured 77 ms front end / 202 ms full on 12k lines of simple bodies; targets are goals, not guarantees.
- **Use-recording cost.** F0a records `Resolution::uses` on every compilation, including the Phase 55 probe resolution; the overhead is unmeasured and belongs to F0b's latency benchmark. If it is material, the index can be built on demand from a smaller trace.
- **Extraction divergence.** The characterization test is the guard. `analysis` and `tn check` must share one order; no second pipeline.
- **Span changes are spec changes.** F0a touches Phases 01, 02 and 43. It starts with the CHANGELOG and revision bumps, not with code.
- **Rename categories depend on spans.** The exact set of categories with exact spans is measured in F0a; unsupported categories are refused, never text-searched.
- **FFI writes cache artifacts.** `import c` may generate `.tn-generated`/action-cache entries (never user sources). This mirrors `tn check`; it is documented and tested.
- **`Send + Sync` compiler state (landed 2026-11-23).** `Symbol` is `Arc<str>`, the shared parse/type caches use `Arc<Mutex<...>>`, and `Project` is `Send + Sync`; two independent projects can be analyzed on separate threads. The LSP still uses one worker per project; per-folder parallel analysis is a later scheduling change (Phase 56 rev 66, Section 5.38).
- **No CI.** Manual gates only.
- **DAP/REPL/playground** are deferred to separate designs. They may reuse `crates/analysis`, but this design does not define their protocols.
- **Resolved in F0a:** `name_span` is a field on `Def` (not a parallel table). Hover docs and untitled buffers are deferred; multi-root workspaces are deferred.
- **F2 completion is scope-approximate.** A local/parameter is offered when its declaration is inside the enclosing function and before the cursor; a shadowed name keeps the nearest declaration. A closure-local can appear outside the closure (no flow-sensitive scope in v1); the phase contract records this boundary.
- **F2 semantic tokens re-lex per request.** There is no token cache; the full-document request lexes the file and colors resolved identifiers on each call. A cache keyed by generation is a Phase 29 optimization, not a v1 requirement.
- **F2 invalid-buffer fallback is position-sensitive.** While a buffer does not parse, completion uses the last coherent front end and the current buffer's cursor context; an edit before the receiver can shift its byte offset and make the retained type lookup stale. The other queries return empty until the buffer parses again.
- **Rev 6 methods after `.` are table-derived and activation-aware, not applicability-checked.** A candidate is offered when the method is registered for the receiver's type definition (or a class base, an implemented interface, a type-parameter bound or the fixed builtin list) and, for an extension, when its block is active at the completed source. The receiver pattern's fine applicability (`Pair<i32>` vs `Pair<T>`), block generics and `where` predicates are not evaluated, and the **E4305** direct-import visibility of an `implements` method is not re-checked; the detail shows the declared signature rather than a receiver instance's substitution; the compiler-builtin methods outside the Â§5.14.1 list and the prelude `Result`/`Optional` extensions are not offered. An associated function is not a member.
- **Rev 7 references are exact-span and real-source only.** A `UseSite` with `exact = false` (a struct-literal type name or a user-variant constructor) is not reported, and a synthetic/generated source (stdlib included) is omitted, so the list is not a textual search result. An alias-bound use is part of the set even though rename leaves it untouched. `documentHighlight` restricts the same set to the requested file, which also prevents a span from another source from being converted with the wrong file's line table; every kind is `Text` because the use index has no access mode.
- **Rev 8 signature help; rev 14/rev 33 complete it.** Rev 14/rev 33 show the candidate list with per-signature documentation, substitute the call's generic arguments into the selected label and answer a function value of `TyKind::Func`; a prelude builtin with no `fn_sigs` entry answers the table's signature (`print`/`println`). The position must be strictly between the call's parentheses. The shared nominal-aware type text feeds hover, completion, inlay hints and signature help.
- **Rev 9 formatting is canonical; rev 19 adds a range projection and the editor options.** A
  full-document request returns one edit over the whole buffer; a range request returns only the line
  hunks that intersect it (the diff is quadratic, so a partial range over a file whose line counts
  multiply beyond 4,000,000 gets no edit). `FormattingOptions` changes the indentation unit and the
  final newline only; the canonical style remains `tn fmt`'s, `trimTrailingWhitespace` cannot restore
  removed spaces, and alignment not a multiple of four is untouched. A file the parser rejects is not
  formatted, so the editor keeps the buffer.
- **Rev 10 workspace symbols are an outline projection; rev 17 ranks the match; rev 61 adds the 3.17 resolve split.** Matching is a case-insensitive fuzzy match (exact, prefix, word-boundary run/abbreviation, substring, gap-tolerant subsequence; ties by skipped characters, name length and path/position), only the compilation's real source files are reported (a synthetic or generated source is absent). A client with `workspace.symbol.resolveSupport` receives nested `WorkspaceSymbol`s with a URI-only location and `{uri, range}` in `data`; `workspaceSymbol/resolve` fills the location from that data without re-querying. A flat client still receives `SymbolInformation` with its range. A file added to the project is visible after the next analysis, not incrementally.
- **F3 rename is exact-span dependent.** A struct literal field, a variant literal field, an enum
  pattern variant, a contextual variant and an attribute now carry exact member spans (Phase 01 rev
  25); without them a field, type or variant rename could silently miss an occurrence. A non-exact
  use still refuses the whole edit.
- **F3 aliases are binding-aware.** `UseSite.via_alias` (Phase 02 rev 9) separates an explicit import
  alias from the declaration's own spelling. A declaration rename never rewrites alias uses; an
  alias rename never rewrites another binding's uses.
- **F3 code actions are single-file and diagnostic-derived.** The server ignores the client's
  diagnostic list and uses its own generation; a stale generation returns no actions. W3201 reuses
  the compiler's unique suggestion instead of adding a diagnostic field.
- **F3 does not index struct patterns.** They are parsed but have no checking or lowering in v1,
  so their type/field names are not uses; a rename leaves them untouched. Implementing struct
  patterns must add the exact uses.
- **Rev 12 slot boundary; rev 18 makes both sides opt-in.** A method rename follows the connected
  interface/virtual slot component; by default it joins two unrelated same-name interfaces when one
  implementer method fills both, and a stdlib/dependency slot is refused because a component
  declaration is outside the root package. With `renameSplitSharedImplementers` the selected
  interface's side is renamed and the shared implementer is duplicated (a virtual/recursive
  implementer and a selection on the implementer itself are refused); with
  `renameOutsideRootPackage` a dependency's real files are editable while a synthetic/generated
  source remains refused. A member rename does not edit calls that spell the group name, an alias
  rename stays in its declaring module because aliases are module-local, and a `type` alias has no
  `DefId`. Rev 5 adds `prepareRename` on the same rename targets; rev 11/12/18 extend the same
  target resolution.
- **Rev 13 module completion is export-only and import/path-keyed.** A module is recognized by an
  import whose whole path is a module, a module alias, or a single-segment root path already loaded;
  a named-declaration import is not a namespace and a multi-segment fully-qualified path is not
  parsed backwards. A local value that shadows the module name wins because the value type is looked
  up first, and only the module's `ExportMap` is offered.
- **Rev 14 hover documentation and type text are query-layer; rev 33 extends them.** Hover shows the
  contiguous `//` block or `/* ... */` block above a resolved declaration; a blank line, a directive,
  an unterminated block or a code line ends it, and a type-only position documents the nominal type.
  The shared text names nominal types and the common wrappers; every other kind still uses
  `TyCtx::display`. Rev 33 also gives every signature candidate its documentation and substitutes the
  call's generics into the selected label.
- **Rev 15 access modes are assignment-target based.** A value/field/storage use is `Write` only when
  it is the target of a plain or compound assignment; a use passed to a `write` parameter is not
  classified, and a method/type/variant/const is `Text`. A coarse use covers its enclosing node and
  the exact record wins for the same node.
- **Rev 16 hints are selected-declaration and recorded-type based.** A parameter hint needs the
  checker-selected declaration with `fn_param_defs` names; a self-naming argument, a receiver, an
  extra argument and a call with no recorded declaration contribute nothing. A `for type`/`for
  field`/`for item` handle gets no hint (it is a compile-time entity), a destructuring `for` pattern
  is covered through its own pattern bindings, and a binding whose type stayed open is skipped.

### F27 - Navigation, virtual standard-library documents, hover and signature help - **landed 2026-11-22**

- **Standard-library document:** a declaration in `<stdlib:core.cmp>` maps to
  `typednative-stdlib:/core.cmp`. The custom request `typednative/stdlibContent` returns the loaded
  source or the embedded table's text; the VS Code client registers a
  `TextDocumentContentProvider` for the scheme and marks the opened document as TypedNative. The
  document is read-only and is never analyzed or edited.
- **Navigation:** `analysis::navigation` projects the definition, conformance, inheritance and
  interface tables. `implementation_spans` returns interface implementers/sub-interfaces, class
  subclasses and the connected interface/virtual method component (the same `slot_members` rename
  uses). `prepare_type_hierarchy`/`type_hierarchy_supertypes`/`type_hierarchy_subtypes` return
  nominal items with a decimal `DefId` as `data`. `selection_ranges` walks the AST spans (item,
  parameter/type, method, block, statement, expression, pattern) plus the lexical word and the file.
  `document_links` resolves a C import header (source directory, `c_include_paths`, package
  `src`/root) and a module import (loaded graph, package `.tn`, or the stdlib virtual document).
- **Type hierarchy capability:** the pinned `lsp-types` 0.97 has no static
  `typeHierarchyProvider` field, so the server records the intent in `experimental` and registers
  `textDocument/prepareTypeHierarchy` dynamically after `initialized` when the client supports
  dynamic registration, with a `file`/`typednative` document selector.
- **Hover:** a `/* ... */` block is documentation as well as a `//` run (the delimiters and the
  usual leading `*` are stripped, an unterminated block ends the block), and a position with only a
  type documents the nominal type's declaration.
- **Signature help:** each candidate carries its declaration's documentation (a builtin carries the
  table's description); the selected label substitutes the call's generic arguments (receiver type
  arguments plus `call_substs`), and a callee of type `TyKind::Func` answers from the function type
  with the callee's name and no parameter names.
- **Tests:** `crates/analysis/tests/navigation.rs` (5), hover block/type in `frontend.rs`, the
  signature cases (documentation, substitution, function value), the session navigation/stdlib/link
  cases and the protocol navigation, stdlib, document-link and dynamic-registration cases.
- **Boundaries:** the standard-library document is read-only and a generated namespace still has no
  location; selection ranges are AST spans plus the lexical token, not a comment/literal parser;
  C-header links use the analysis include paths, not a `build.tn`'s arbitrary roots; a function
  value has no declared parameter names and no documentation.

### F28 - Launch configuration - **landed 2026-11-23**

- **Specification:** Phase 56 rev 59 (Section 5.34, D52, T56.8.116, W74).
- **Contribution:** the client declares the `typednative` debug type (launch only), its
  `configurationAttributes.launch` schema (`program`, `executable`, `args`, `cwd`, `env`, `noBuild`,
  `release`), an initial `launch.json` configuration and the `onDebugResolve:typednative` activation
  event. `TypedNative: Debug Program` starts the same configuration for the active `.tn` file.
- **Build:** unless `noBuild` is set, `tn build` runs through `typednative.tn.path`, with `-O2` for
  `release`, from the package root (walking up to `package.tn.json`) or the source's directory; the
  output streams to the Debug Console and a non-zero exit fails the launch.
- **Executable:** an explicit `executable` wins; otherwise the package's
  `target/<debug|release>/<stem><exe>` or the standalone source directory's `<stem><exe>`. The child
  inherits `cwd`/`env`, streams stdout/stderr to the Debug Console and ends the session on exit;
  `disconnect`/`terminate` kills it.
- **Boundary:** this is a launcher, not a debugger. `setBreakpoints` answers unverified breakpoints
  that never stop; stepping, variables, call stacks, threads, attach, REPL and a full DAP debugger
  remain the separate design. The feature is client-side only: it adds no LSP request, server state
  or compiler rule.
- **As built:** `editors/vscode/src/debugConfig.ts` (pure helpers), `debug.ts` (the inline DAP
  adapter and registration), the package contribution and the extension unit tests.
- **Verification:** `npm run compile`, `npm test` (6 launch cases plus the schema/contribution case),
  and `npm run package`; a real package built with `tn` produced and ran
  `target/debug/main.exe` and `target/release/main.exe`, and the compiled helpers derived the same
  paths.

### F29 - Persistent per-source parse cache - **landed 2026-11-23**

- **Specification:** Phase 56 rev 60 (Section 5.35, D53, T56.8.117, W75).
- **Cache:** one `ParseCache` per session, shared by every analysis. Key: source name + content
  hash (effective text) + `partial_moves`; value: the pristine `Crate` and parse diagnostics. The
  AST is cloned before the post-parse rewrites, so the cached copy never accumulates synthetic
  items.
- **Identity:** the cache owns the persistent `SourceMap`; each analysis clones it and calls
  `SourceMap::intern`. An unchanged file keeps its `SourceId`; a changed file keeps the id with
  replaced text (a miss). A node-id high-water mark keeps later parses above every cached id.
- **Accounting:** `ParseCacheStats` reports `hits`, `misses`, `entries` and `sources`; the cache is
  capped at 512 entries and evicts the oldest first, keeping the source table.
- **Reachability:** a cached AST can outlive the compilation that used it, so
  `FrontendData::reachable_sources` limits `workspace/symbol`, `Frontend::source_id` and the LSP
  watched-file hashes to the current compilation.
- **Boundary:** parse only. Discovery, resolution, the whole-crate type check and the semantic
  stages still run on a parse-level analysis; the compilation type cache of F32 (rev 63) is the
  separate type-stage optimization. The cache is in memory and is not shared across sessions or
  persisted to disk.
- **As built:** `crates/span/src/lib.rs` (`SourceMap::intern`, the name index, `Interned`),
  `crates/resolve/src/loader.rs` (`ParseCache`, `ParseCacheStats`,
  `discover_with_semantics_and_cache`), `crates/analysis/src/frontend.rs` (`SharedParseCache`,
  `Project::with_cache`/`with_virtual_cache`, cache-backed root parse and discovery,
  `reachable_sources`), `crates/analysis/src/{symbols,query}.rs` and `tools/lsp/src/session.rs`
  (filtering and the session-owned cache).
- **Verification:** the analysis tests above, the span intern test, the session test, and the whole
  `tools` suite.

### F30 - `workspaceSymbol/resolve` - **landed 2026-11-23**

- **Specification:** Phase 56 rev 61 (Section 5.19.2/5.19.4, D54, T56.8.118, W76).
- **Protocol stack:** `tower-lsp-server` 0.22.0 with `lsp-types` 0.97 replaces `tower-lsp` 0.20 /
  `lsp-types` 0.94.1. The URI type is `lsp_types::Uri` (`fluent-uri`); `UriExt` supplies
  `from_file_path`/`to_file_path`, and `path_uri` strips the Windows verbatim prefix before building
  a `file:` URI so locations stay canonical.
- **Capability:** `workspaceSymbolProvider` is `WorkspaceSymbolOptions { resolveProvider: true }`.
  A client that declares `workspace.symbol.resolveSupport` receives nested `WorkspaceSymbol`s with
  a URI-only `location` and `data: { uri, range }`; a client without it receives flat
  `SymbolInformation` with the full location.
- **Resolve:** `workspaceSymbol/resolve` parses `data.uri`/`data.range` and returns the same item
  with a full `Location`; it never re-runs the analysis. Missing/malformed data returns the item
  unchanged.
- **Boundary:** the resolve data is computed from the outline answer; there is no server-side symbol
  store, no opaque id table and no incremental update. The flat path is retained for older clients.

### F31 - Live rename options - **landed 2026-11-23**

- **Specification:** Phase 56 rev 62 (Section 5.8.5, D55, T56.8.119, W77).
- **Flow:** `workspace/didChangeConfiguration` re-reads `typednative.rename.outsideRootPackage` and
  `typednative.rename.splitSharedImplementers` (or the flat `rename.*` shape), updates the server's
  option set, every project worker/session and the already-analyzed `Frontend`/`current` options,
  then schedules the ordinary refresh.
- **Effect:** a rename answered before the next analysis already uses the new opt-in; the refresh
  keeps the following generation coherent. No worker restart or new analysis is required for the
  live answer.
- **Boundary:** analysis switches (`typednative.analysis.*`) still require the refresh; only the
  rename opt-ins are query-time and are written into the live front end.

### F32 - Persistent compilation type cache - **landed 2026-11-23**

- **Specification:** Phase 56 rev 63 (Section 5.36, D56, T56.8.120, W78).
- **Unit:** one entry per compilation, because the checker's tables are crate-wide. The key is the
  normalized root, the sorted `(source name, content hash)` list of the reachable sources, a hash of
  the type-affecting `AnalysisOptions` (rename opt-ins excluded) and a deterministic package-graph
  hash; the value is the coherent `FrontendData` plus its diagnostics.
- **Hit:** after parsing/discovery/layer checks, a hit returns a clone with the current parse-cache
  `SourceMap` and skips resolution, the prelude/visibility/trusted checks and
  `ty::check_configured`; the semantic stage still runs. A miss runs and stores the result.
- **Identity:** `<prelude>` is interned in the parse source map so cached prelude spans stay valid.
- **Accounting:** `TypeCacheStats` reports `hits`, `misses` and `entries`; four entries are kept in
  memory with oldest-entry eviction, and nothing is persisted.
- **Boundary:** an exact hit requires the whole compilation; rev 70 (F35) adds per-module reuse for a
  body-only edit, while a declaration change or a body edit that moves a crate-global `DefId` still
  invalidates the whole type work. A restart starts cold; the key includes the root path, so the same
  sources at another path miss.
- **As built:** `crates/analysis/src/type_cache.rs`, the `Clone` derives on the front-end data and
  tables, `Project::with_caches`/`with_virtual_caches`, the cache lookup/insert in
  `analyze_frontend`, and the session-owned cache in `tools/lsp/src/session.rs`.
- **Verification:** the analysis cache tests, the session generation test, the dependency-package
  test, and the whole `analysis`/`tools` suites.

### F33 - Deprecated diagnostic tag - **landed 2026-11-23**

- **Specification:** Phase 56 rev 64 (Section 5.5.6, D57, T56.8.121, W79), with Phase 32 rev 12
  (Section 5.8, W3202/E3210).
- **Compiler source:** `@deprecated` on a named declaration (a function/method, a
  struct/class/enum/distinct type, an enum variant, a struct/class field, a `const` or a top-level
  `let` global), with an optional positional string message. Every recorded use warns W3202; the
  declaration itself does not. A malformed marker or a local binding is E3210.
- **Protocol:** `protocol::Diagnostic.deprecated` is true for W3202, and `to_lsp_diagnostic` builds
  the tag list from `unnecessary` and `deprecated`; W0302 keeps `Unnecessary`.
- **Explanation:** `diag::explain` carries W3202, so the diagnostic gets the shared
  `codeDescription` link and `tn explain W3202` answers.
- **Boundary:** the marker is diagnostic-only (no visibility, layout, codegen or overload effect);
  completion items are not marked deprecated in this revision.
- **Verification:** the two attribute fixtures, the `ui` marker run, the protocol tag test and the
  whole `tools` suite.

### F34 - Non-local documents and remote editing - **landed 2026-11-23**

- **Specification:** Phase 56 rev 67 (Section 5.39, D60, T56.8.124, W82).
- **Document store:** `VirtualDocuments` maps a client URI to an absolute virtual analysis path;
  `open_document_path` registers every non-`file:` `languageId = "typednative"` document (the path is
  under `<temp>/typednative-virtual/` with a URI hash), and `document_path` resolves `file:` or a
  registered virtual path.
- **Lifecycle:** `didChange` (full/ranged), `didSave` (keeps the overlay) and `didClose` (clears
  diagnostics/overlay/maps and restores the previous input) go through the same `schedule` path as a
  local file.
- **Results:** `path_uri` maps every diagnostic/query/edit result back to the client URI; the
  analysis is the existing virtual single-file project (synthetic package, no manifest discovery).
- **Boundary:** no remote filesystem provider and no remote sibling/workspace enumeration; a remote
  root is accepted but not treated as a local package root.
- **Verification:** the `vscode-remote://` protocol test and the retained untitled test.

### F35 - Per-module type-result reuse - **landed 2026-11-24**

- **Specification:** Phase 56 rev 70 (Section 5.36, D61, T56.8.127, W85).
- **Candidate:** a retained entry with the same root, options, source names, package structure and
  parse-cache identity is considered after an exact miss. Every content-changed source must have the
  same declaration fingerprint (text with function/method bodies blanked; `meta` bodies and
  free-function bodies that declare nested items stay whole).
- **Safety gates:** the resolved definition sequence (kind/name/parent/index, locals and parameters
  included) must match, and the checker's fresh `TyCtx` must have the cached declaration count and an
  identical kind prefix; it then appends the cached suffix so cached `TyId`s keep their meaning.
- **Reuse:** the cached tables and per-node maps, plus the unchanged sources' body/finish diagnostics,
  are adopted; only the changed sources' top-level items are checked, and `<prelude>` is always
  re-checked because it is parsed at a new node-id start. `finish` runs once with deprecation and
  receiver-path diagnostics re-derived and pending bounds/tail retained.
- **Boundary:** a body edit that adds/removes/reorders a local, parameter, `static let` or nested
  declaration falls back to the full check; the parse cache must be the same instance; the semantic
  stage still runs over the whole crate.
- **Verification:** `a_body_only_edit_reuses_the_unchanged_modules_type_result` (diagnostic parity
  with a fresh analysis, MIR lowering, local fallback, declaration fallback) and
  `incremental_reuse_covers_the_synthetic_prelude`.

### F36 - Build/run `--trusted-report` - **landed 2026-11-24**

- **Specification:** Phase 56 rev 71 (Section 5.37, T56.8.128, W86).
- **Path:** `build_analysis::applicable` accepts `--trusted-report`; after the analysis emits the
  diagnostics and before entry validation/codegen, a coherent result prints the resolved
  `data.resolution.trusted` listing through `pipeline::print_trusted`.
- **Boundary:** a front-end error suppresses the listing (the old pipeline returned before its
  report); a semantic-stage error does not (the listing preceded HIR there). `tn lint trusted`, an
  unknown lint and the dump/explain surfaces stay on the old pipeline.
- **Verification:** `trusted_report_on_build_and_run_uses_the_analysis_result` (listing, trace marker,
  and the program output for both commands).

## 18. Specification impact

This Design and its feature Plan are **documents only**. They do not change a frozen phase and do not require a CHANGELOG entry.

When F0a starts, the span additions change Phase 01, Phase 02 and Phase 43: CHANGELOG first, revisions, banners, status files and the README/IMPLEMENTATION_PLAN synchronization.

The v1 contract is adopted by **Phase 56 rev 1** (2026-11-21); Phase 29 rev 7 points its LSP section at it. Rev 2 adds F2 and Phase 29 rev 8 points the whole Â§5.2 at Phase 56. Rev 3 specified F3 and revised **Phase 01 rev 25** (exact member spans) and **Phase 02 rev 9** (`UseSite.via_alias` and the exact member uses); both are additive tooling data, implemented in W12. Rev 4 records the F3 implementation and the test-plan corrections. Rev 11 adds method/type-alias/overload rename from existing records (Phase 03 rev 31's `type_alias_uses`, `Resolution::overload_groups` and `OverloadDecl.members`), so it revises no other phase. Rev 12 adds one editor-facing record in `ty` (`method_use_defs`, the contract/default declaration named by a dynamic interface/bound/default call), so it changes no language rule, diagnostic code or lowering. Rev 13 adds none either: module-member
completion projects the existing `ModuleGraph`/`ExportMap` and changes no compiler state. Rev 14 adds
no compiler state either: the shared type text and hover documentation are query-layer text over the
existing `Def` spans and tables, and the overload candidates read `Resolution::overload_groups`.
Rev 15 adds no compiler state either: the assignment-target set is AST data and the coarse/exact
projection reads the existing `UseSite` index. F0b is an internal compiler refactor and does not
change a language rule.

Revs 34-67 are query/protocol/client layers over the existing records: inlay labels read the AST
access and the closure's function type, semantic tokens read the same `Def`/`UseSite`/member tables
plus the new `Resolution::module_alias_uses` (an editor-use record, no language rule) and the
parser's type-argument delimiter spans, rename uses that record, analysis settings pass the existing
`AnalysisOptions`, the diagnostic tag maps one existing warning, the large-file formatter keeps a
prefix/suffix hunk, a watched-file event is filtered to sources and manifests and compared with the
project's analyzed source hashes (rev 57), the live rename options update the analyzed front end
without waiting for a new analysis (rev 62),
`codeAction/resolve`
defers the already-computed edit in `data`, the token list is cached per generation/path, the
work-done progress reads the worker's stage events, `module_move_plan` projects the module graph
and import spans, the call hierarchy index owns the declaration entries and the checker-selected
call edges once per generation (rev 58), the persistent parse cache reuses pristine module ASTs
across generations (rev 60), the symbol resolve split uses the 3.17 URI-only form for resolving
clients (rev 61), the numeric inlay hints read the checker's recorded
conversion/result types
(`CheckResult::numeric_coercions` and `types`), the E4305 visibility fix reads the compiler's
"not exported" note span plus the declaration AST item, the Test Explorer discovers `@test`
functions lexically and runs one `tn test` process per test, the diagnostic `codeDescription`
reads the same `diag::explain` table as `tn explain`, the workspace pull walks every `.tn` file
and analyzes each folder input plus each uncovered file, a member rename/reference includes the
overload-group call that selected it, a progress cancel sets the `diag::cancel` flag that the
parser/resolver/checker loops and the semantic stage boundaries poll, and an untitled buffer is a
virtual project at a never-written temporary path whose results map back to the original URI. Every
workspace folder keeps its own worker/`Session` with per-project diagnostics merged for pull and
path-routed queries (rev 54), so an inactive folder answers without being opened. A document pull
also coordinates the other files of the same project through `relatedDocuments`, keyed by the
project's publication generation (rev 55), and a custom range request filters that publication by a
UTF-16 range (rev 56). The compilation type cache reuses a coherent `FrontendData` keyed by the
compilation's source hashes, type-affecting options and package graph (rev 63); rev 70 adds
per-module reuse for a body-only edit whose declarations and definition sequence are unchanged.
W3202 (a use of a declaration marked `@deprecated`) is published with `DiagnosticTag.Deprecated`
(rev 64). Rev 65 is
not a query layer: it routes `tn build`/`tn run` through the same front end and semantic stages,
sharing the persisted `GenerationState` and the native-test text filter while build actions, codegen
and link stay in the driver. Rev 66 makes the analysis state thread-safe (`Symbol` as `Arc<str>`,
`Arc<Mutex<...>>` caches, `Project: Send + Sync`), so independent projects can analyze in parallel;
the LSP keeps one worker per project. Rev 67 accepts non-local client URIs as virtual documents and
maps every result back to the client URI, enabling remote editing without a remote filesystem
provider. No language rule, diagnostic code, codegen or link step changes.


### Rev 80 follow-up — project cancellation and real host validation (2026-11-29)

Phase 56 rev80 supersedes the earlier process-wide cancellation description: each worker analysis
generation owns a token, bound while its compiler passes run. The shared progress token cancels
only its current owner. Different projects and newer generations cannot clear or inherit that
request. Ordinary edit supersession still uses generation gating, preserving coherent-front-end
fallback for incomplete-buffer completion. A cancelled parse is not reusable cache state.

Test Explorer discovery follows existing nested grouped attributes. `npm run test:host` now runs
against installed VS Code with an isolated profile, extensions directory and fixture workspace;
its real-provider smoke is separate from Node unit tests. Visual Test Explorer/debugger inspection is
not implied. Current implementation evidence is in `docs/status/editor-follow-up-delivery.md`.
