# Phase 56 - Editor Tooling (LSP v1)

> **Revision:** 81 - **Spec:** draft
> **Implementation status:** Partial (rev 81 requested editor parity implemented/verified 2026-11-29; documented limits remain; rev 80 grouped tests/project cancellation and real Extension Host validation implemented/verified 2026-11-29; rev 79 editor parity corrections implemented/verified 2026-11-28; F1 delivered 2026-11-21: LSP server, protocol and VS Code client; F2 delivered 2026-11-21: document symbols, semantic tokens, inlay hints and completion; F3 delivered 2026-11-21: broad rename and six quick fixes, W12-W15; rev 5 adds `prepareRename` on 2026-11-22, W16; rev 6 adds method completion after `.` on 2026-11-22, W17; rev 7 adds references and document highlights on 2026-11-22, W18; rev 8 adds signature help on 2026-11-22, W19; rev 9 adds formatting on 2026-11-22, W20; rev 10 adds workspace symbols on 2026-11-22, W21; rev 11 adds method, type-alias and overload rename on 2026-11-22, W22; rev 12 follows an interface/virtual slot across its declarations on 2026-11-22, W23; rev 13 adds module-member completion on 2026-11-22, W24; rev 14 adds hover documentation, shared type text and overload candidates on 2026-11-22, W25; rev 15 indexes coarse references and access-mode highlights on 2026-11-22, W26; rev 16 adds parameter/call-site and `for`/`match` inlay hints on 2026-11-22, W27; rev 17 ranks workspace symbols with a fuzzy/camel-case match on 2026-11-22, W28; rev 18 adds the outside-root rename opt-in and the shared-implementer split on 2026-11-22, W29; rev 19 adds range formatting and `FormattingOptions` on 2026-11-22, W30; rev 20 adds pull diagnostics on 2026-11-22, W31; rev 21 adds the call hierarchy on 2026-11-22, W32; rev 22 adds the packaged `.vsix` with a bundled server on 2026-11-22, W33; rev 23 adds multi-root workspaces on 2026-11-22, W34; rev 24 packages the extension's runtime dependencies and verifies the `.vsix` on 2026-11-22, W35; rev 25 covers native members, type receivers and attributes in hover/completion on 2026-11-22, W36; rev 26 adds folding ranges and go to type definition on 2026-11-22, W37; rev 27 adds code lenses and VS Code tasks on 2026-11-22, W38; rev 28 adds typed-expression coverage, faithful type text, the builtin table, vector/tuple/range members and token precedence on 2026-11-22, W39; rev 29 adds import completion/hover and the active-file input on 2026-11-22, W40; rev 30 preserves diagnostic note text and runs the analysis worker on the compiler's stack, with the whole corpus as a parity sweep on 2026-11-22, W41-W42; rev 31 completes the exported names of a named import after a module path on 2026-11-22, W43; rev 32 completes group/alias imports, auto-import, struct-literal fields, variants, type/attribute positions, snippets/resolve, the remaining keywords and multi-segment module members on 2026-11-22, W44-W45; rev 33 adds navigation (declaration, implementation, type hierarchy, selection ranges and document links), read-only virtual standard-library documents, block/type documentation in hover, and per-signature documentation, generic substitution and function values in signature help on 2026-11-22, W46-W47; rev 34 adds explicit access/handle labels and closure-parameter inlay hints, the manifest schema, snippets, status bar, `fmt`/`lint`/`explain` tasks, problem matchers and `workspace/executeCommand` on 2026-11-23, W48; rev 35 adds semantic-token modifiers, the range and delta requests and the missing token sources on 2026-11-23, W49; rev 36 adds module-alias rename and the standard-library virtual reference location on 2026-11-23, W50; rev 37 adds live analysis settings, the server's command-line switches and incremental document sync on 2026-11-23, W51; rev 38 tags a discarded `Result` diagnostic as unnecessary on 2026-11-23, W52; rev 39 answers a partial range formatting on a very large file with one coarse hunk on 2026-11-23, W53; rev 40 ignores an unrelated watched-file event and reanalyzes only a source/manifest change on 2026-11-23, W54; rev 41 adds `codeAction/resolve` for clients that defer the edit on 2026-11-23, W55; rev 42 caches the full semantic-token list per generation/path on 2026-11-23, W56; rev 43 records generic angle-bracket delimiter spans and splits a merged `>>` into separate operator tokens on 2026-11-23, W57; rev 44 reports analysis progress and exercises `$/cancelRequest` on a queued request on 2026-11-23, W59; rev 45 rewrites imports when a module file is moved on 2026-11-23, W60; rev 46 shows implicit numeric widening and a promoted operator result as inlay hints on 2026-11-23, W61; rev 47 adds the E4305 cross-file visibility quick fix on 2026-11-23, W62; rev 48 adds the VS Code Test Explorer controller on 2026-11-23, W63; rev 49 maps a written diagnostic-code explanation to `codeDescription` and the `typednative-doc:` virtual document on 2026-11-23, W64; rev 50 turns `workspace/diagnostic` into a full workspace scan on 2026-11-23, W65; rev 51 records the selected overload member at group-name calls and includes them in rename/references on 2026-11-23, W66; rev 52 cancels the running analysis cooperatively on `window/workDoneProgress/cancel` on 2026-11-23, W67; rev 53 analyzes `untitled:` buffers as virtual projects on 2026-11-23, W68; rev 54 analyzes every workspace folder simultaneously with one session per folder on 2026-11-23, W69; rev 55 coordinates the related files of a project in a pull report on 2026-11-23, W70; rev 56 adds the `typednative/diagnosticsInRange` filter on 2026-11-23, W71; rev 57 invalidates watched files per analyzed source and reanalyzes only the affected project on 2026-11-23, W72; rev 58 builds one call-hierarchy index per generation and reuses it on 2026-11-23, W73; rev 59 adds the launch-only `typednative` debug configuration on 2026-11-23, W74; rev 60 reuses parsed modules across analysis generations through a persistent per-source parse cache on 2026-11-23, W75; rev 61 upgrades the protocol stack and adds `workspaceSymbol/resolve` on 2026-11-23, W76; rev 62 applies live rename options to the analyzed front end on 2026-11-23, W77; rev 63 caches a coherent compilation's type result keyed by sources, options and package graph on 2026-11-23, W78; rev 64 publishes a use of a `@deprecated` declaration (compiler W3202) with `DiagnosticTag.Deprecated` on 2026-11-23, W79; rev 65 routes `tn build`/`tn run` through the analysis result with a shared `GenerationState` and the native-test text filter on 2026-11-23, W80; rev 66 makes `Symbol`, the shared caches and `Project` `Send + Sync` so two projects can analyze on separate threads on 2026-11-23, W81; rev 67 accepts non-local client URIs as virtual documents so remote editing works through the client URI on 2026-11-23, W82; rev 68 builds the ABI manifest and checks its baseline from the analysis result on 2026-11-23, W83; rev 69 routes `tn check --trusted-report` and `tn lint context` through the analysis result on 2026-11-23, W84; rev 70 reuses unchanged modules' checked results on a body-only edit on 2026-11-24, W85; rev 71 routes build/run `--trusted-report` through the analysis result on 2026-11-24, W86; rev 4 corrected the test-plan rows that still described the rev 2 boundary) - detalhes e historico: [`docs/status/phase-56.md`](../status/phase-56.md)

> **Dependencies:** 01 (AST spans), 02 (`Def`/`Resolution`), 43 (imports), 44 (packages and build graph), 49C (`import c`), 00 rev 4 (no CI)
> **Inputs:** `crates/analysis`, the span/diagnostic/resolution/type tables, the package and build-graph state
> **Outputs:** the `typednative-lsp` protocol contract, `tools/lsp`, `editors/vscode`, a measured latency record
> **Estimate:** 2-4 weeks

<!-- revision-notes -->
> **Revision:** 81 (draft) - 2026-11-29: remaining parity follow-up in progress: checker-owned completion applicability/details, folder moves/notifications and inner-item cancellation. Full scope/evidence: `docs/superpowers/plans/2026-11-29-editor-remaining-parity.md`.
>
> **Revision:** 80 (draft) - 2026-11-29: cancellation belongs to the progress-owning project/generation, with compiler polling bound to that token; lexical test discovery expands nested grouped attributes and gains an isolated real Extension Host smoke.
>
> **Revision:** 79 (draft) - 2026-11-28: project/generation-scoped hierarchy follow-ups replace cross-project decimal-key probing; cleared optional target settings restore defaults and a null trusted budget removes the limit. No language semantics change.
>
> **Revision:** 78 (draft) - rev 78 (2026-11-25): `tn lint trusted` runs through the analysis (`AnalysisOptions::stop_after_resolution`, `Project::resolved_trusted`). Section 5.37.
>
> **Revision:** 77 (draft) - rev 77 (2026-11-25): `tn check --emit-tokens` and `--emit-resolution` run through the analysis. Section 5.37.
>
> **Revision:** 76 (draft) - rev 76 (2026-11-25): the MIR and report dumps (`--emit-mir`, `--emit-alias`, `--emit-loops`, `--explain-memory`, `--explain-parallel`) run through the analysis; `Semantic` carries the alias effects and storage decisions. Section 5.37.
>
> **Revision:** 75 (draft) - rev 75 (2026-11-25): `tn check --emit-ast` and `--emit-hir` run through the analysis (the AST after a clean front end, the HIR once lowered and checked). Section 5.37.
>
> **Revision:** 74 (draft) - rev 74 (2026-11-24): native-test files and `--keep-native-tests` run through the analysis (text filter or none, root text from the session). Section 5.37.
>
> **Revision:** 73 (draft) - rev 73 (2026-11-24): the package is platform-specific (`vsce package --target <platform>-<arch>`, named `typednative-<platform>-<arch>-<version>.vsix`) and the README documents publishing; the publisher, repository URL, icon and license are the maintainer's to set. Section 5.21.
>
> **Revision:** 72 (draft) - rev 72 (2026-11-24): **source-level debugging on a native engine.**
> The `typednative` debug type builds with `tn build` and delegates to `lldb-dap`, which owns
> breakpoints, stepping, stacks and variables; the `-O0` build now carries the debug information it
> needs (Phase 06 rev 7, Phase 08 rev 10). Without an engine the rev 59 launcher remains and says
> that breakpoints do not stop. Section 5.34, D62, T56.8.129/T56.8.130 and W87 record it.
>
> **Revision:** 71 (draft) - rev 71 (2026-11-24): **build/run `--trusted-report`.** The ordinary
> `tn build`/`tn run` analysis path prints the resolved trusted listing from
> `FrontendData.resolution.trusted` through the shared `print_trusted`. A front-end error suppresses
> it; a semantic-stage error does not. `tn lint trusted`, an unknown lint and the dump/explain
> surfaces stay on the old pipeline. Section 5.37, T56.8.128 and W86 record it; no language rule or
> diagnostic change.
>
> **Revision:** 70 (draft) - rev 70 (2026-11-24): **per-module type-result reuse.** On an exact
> compilation-cache miss, a retained entry with the same source names, options, package structure and
> parse-cache identity is reused when every changed source's declaration fingerprint (text with
> bodies blanked) and the resolved definition sequence match. The checker verifies the declaration
> `TyCtx` prefix, absorbs the cached universe, seeds the cached tables/maps and unchanged sources'
> body/finish diagnostics, checks only the changed top-level items, and lets `<prelude>` be re-checked
> on its new node ids. A body edit that changes crate-global `DefId`s falls back. Section 5.36,
> D62, T56.8.127 and W85 record it; no language rule or diagnostic change.
>
> **Revision:** 69 (draft) - rev 69 (2026-11-23): **trusted report and `tn lint context` on the analysis
> path.** `tn check --trusted-report` prints the resolved `trusted` listing from the analysis result;
> `tn lint context` runs `Project::analyze_frontend` (the old pipeline stops after the type check) and
> reports W5101 plus its summary through the shared `lint::report_context_uses`. `tn lint trusted` and
> an unknown lint keep the old pipeline, as do `--trusted-report` with `build`/`run`. Section 5.37,
> T56.8.126 and W84 record it; no language rule or diagnostic change.
>
> **Revision:** 68 (draft) - rev 68 (2026-11-23): **ABI manifest and baseline on the analysis path.**
> `emit_abi_manifest` is shared by `tn check --emit-abi` and `tn build`/`tn run` with `--emit-abi` or
> an ABI baseline. The checked analysis tables build the manifest; the build prints/writes
> `<output>.tnabi`, compares the baseline (E5314/E5315/E5311) and continues to codegen. The old
> pipeline calls the same helper. Section 5.37, T56.8.125 and W83 record it; no language rule,
> diagnostic code or codegen change.
>
> **Revision:** 67 (draft) - rev 67 (2026-11-23): **non-local documents and remote editing.** The
> server accepts every non-`file:` client URI (`untitled:`, `vscode-remote:`, another virtual FS) as
> a document. A `VirtualDocuments` map assigns an absolute, never-written `.tn` path under
> `<temp>/typednative-virtual/` (URI hash for uniqueness); `document_path`/`open_document_path` route
> open/change/save/close and every query, and `path_uri` maps results back to the client URI. A save
> keeps the overlay; a close clears diagnostics/overlay/mappings and restores the previous input. A
> remote document is a virtual single-file project; remote workspace roots are accepted but remote
> sibling imports are not enumerated. Section 5.39, D60, T56.8.124 and W82 record it. No language
> rule, diagnostic code or codegen change.
>
> **Revision:** 66 (draft) - rev 66 (2026-11-23): **thread-safe analysis state.** `Symbol` is
> `Arc<str>` and the shared parse/type caches are `Arc<Mutex<...>>`, so `Project` is `Send + Sync`
> and two independent projects (or two projects sharing the caches) can run
> `analyze_frontend`/`analyze_semantics` on separate threads. The LSP keeps one worker per project;
> per-folder parallel scheduling is unchanged. Section 5.38, D59, T56.8.123 and W81 record the
> contract; no language rule, diagnostic code, codegen or LSP protocol changes.
>
> **Revision:** 65 (draft) - rev 65 (2026-11-23): **F0b build/run adoption.** `tn build`/`tn run` run
> the ordinary source-only path's front end and semantic stages through `analysis::Project`, with
> the driver's persisted `GenerationState` shared through `AnalysisOptions` (generated namespaces
> restore across builds) and the native-test text filter applied to every loaded source. Build-action
> execution, codegen and linking stay in the driver; the LLVM emission/caching block, the entry
> signature (`E5101`) and the linker-symbol collection are shared helpers. The path also covers a
> `build.tn` target/action graph (the driver executes the actions first), public ABI and `--shared`
> compilations, and command-line/C link inputs; `--keep-native-tests`, the frozen C backend and the
> dump/lint/trusted/explain/ABI-manifest surfaces (including an ABI baseline) keep the old pipeline.
>
> **Revision:** 64 (draft) - rev 64 (2026-11-23): **the Deprecated diagnostic tag.** Phase 32 rev 12
> adds the compiler marker `@deprecated` on a named declaration and the warning **W3202** at every
> use (with the optional message as a note). A published W3202 carries
> `DiagnosticTag.Deprecated`; W0302 keeps `Unnecessary`, and the server's tag list is built from both
> flags. Section 5.5.6 is updated; D57, T56.8.121 and W79 are the decision, case and step.
> `diag::explain` gains W3202, so `tn explain W3202` and the `codeDescription` link cover it. No
> other language rule, codegen or link change.
>
> **Revision:** 63 (draft) - rev 63 (2026-11-23): **compilation type cache.** A session owns a
> `TypeCache` beside the rev 60 parse cache. It keys a coherent `FrontendData` plus its diagnostics by
> the normalized root, the sorted `(source name, content hash)` list of the compilation's reachable
> sources, a hash of the type-affecting analysis options (excluding the query-time rename opt-ins) and
> a deterministic package-graph hash. After parsing, discovery and the layer/capability checks, a hit
> returns a clone with the current parse-cache source map and skips resolution, the prelude/extension
> visibility/trusted checks and the whole-crate `ty::check_configured`; a changed module misses and a
> revert can hit the retained older entry. The cache keeps four entries in memory and exposes `hits`,
> `misses` and `entries`; its unit is the compilation because the checker's tables are crate-wide, so
> per-module reuse remains future work. `<prelude>` is interned in the parse source map so cached
> spans stay valid. Section 5.36, D56, T56.8.120 and W78 record the contract. No language rule,
> diagnostic code, codegen or link change.
>
> **Revision:** 62 (draft) - rev 62 (2026-11-23): **live rename options.** A
> `workspace/didChangeConfiguration` notification re-reads `typednative.rename.outsideRootPackage` and
> `typednative.rename.splitSharedImplementers` (flat `rename.*` too), updates the server option set and
> every project worker/session, and now also writes both values into the already-analyzed front end's
> options. A rename answered before the scheduled refresh therefore already uses the new opt-ins; the
> refresh still runs so the next generation keeps them. Section 5.8.5, D55, T56.8.119 and W77 record
> the contract. No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 61 (draft) - rev 61 (2026-11-23): **`workspaceSymbol/resolve`.** The tools workspace
> upgrades `tower-lsp` 0.20 and `lsp-types` 0.94.1 to `tower-lsp-server` 0.22.0 with
> `lsp-types` 0.97, which exposes the LSP 3.17 symbol-resolve model. The server advertises
> `WorkspaceSymbolOptions { resolveProvider: true }`. A client that declares
> `workspace.symbol.resolveSupport` receives nested `WorkspaceSymbol` items whose `location` is the
> file URI only and whose `data` carries the URI and the range; a client without it receives flat
> `SymbolInformation` with the full location. `workspaceSymbol/resolve` reads the opaque `data`,
> returns the same item with `location` filled from the encoded URI and range, and never re-runs the
> analysis; missing or malformed data returns the item unchanged. The upgrade changes the URI type to
> `lsp_types::Uri` (`fluent-uri`) with `UriExt` for file conversions; the server strips the Windows
> verbatim path prefix before making a `file:` URI so locations stay canonical. Section 5.19.2/5.19.4,
> D54 and T56.8.118/W76 record the contract. No language rule, diagnostic code, codegen or link
> change.
>
> **Revision:** 60 (draft) - rev 60 (2026-11-23): **persistent per-source parse cache.** The session
> owns a `ParseCache` shared by every analysis. It is keyed by source name, content hash and
> `partial_moves` and stores the pristine parser output (AST plus diagnostics). The cache's
> `SourceMap` is cloned into each analysis; `SourceMap::intern` reuses the `SourceId` of an unchanged
> file and keeps the id while replacing a changed file's text, so cached spans remain valid. Cached
> ASTs are cloned before the post-parse rewrites and the cache keeps a node-id high-water mark, so ids
> never collide with a cached module. An unchanged file is a hit, a changed/new file a miss; the cache
> is capped at 512 entries with coarse oldest-entry eviction. Sources that left the compilation stay
> in the map (their ids may still be referenced) but `FrontendData::reachable_sources` keeps them out
> of `workspace/symbol`, `Frontend::source_id` and the LSP watched-file hashes. The cache is in memory,
> covers the parse stage, and resolution/type-check/semantic stages still run. Section 5.35, D53,
> T56.8.117 and W75 record the contract. No language rule, diagnostic code, codegen, link or LSP
> protocol change.
>
> **Revision:** 59 (draft) - rev 59 (2026-11-23): **launch configuration.** The VS Code client
> contributes a `typednative` debug configuration with only the `launch` request. It is a launcher,
> not a source-level debugger: `program` (a `.tn` source), optional `executable`, `args`, `cwd`,
> `env`, `noBuild` and `release`. Unless `noBuild` is set, the client runs `tn build` (the configured
> `typednative.tn.path`) with `-O2` for `release`, from the package root found by walking up to
> `package.tn.json` (otherwise the program's directory), and streams the build output to the Debug
> Console; a failed build starts no program. The executable is the `executable` override, otherwise
> `<package>/target/<debug|release>/<stem><exe>` or the standalone program directory's
> `<stem><exe>`. The child inherits `cwd`/`env`, streams stdout/stderr to the Debug Console and its
> exit ends the session; `disconnect`/`terminate` kills it. Breakpoints are answered as unverified
> and never stop; stepping, variables, threads, attach, REPL and a full DAP debugger remain the
> separate design. Section 5.34, D52, T56.8.116 and W74 record the contract. No language rule,
> diagnostic code, codegen, link or LSP protocol change.
>
> **Revision:** 58 (draft) - rev 58 (2026-11-23): **one call-hierarchy index per generation.** The
> analysis now builds a `CallHierarchyIndex` from a complete front end: every function/method
> declaration, its outgoing calls (span and selected definition) and the reverse edges. A session
> caches one index per analysis generation and answers `prepare`, `incoming` and `outgoing` from it;
> a repeated query at the same generation does not walk the AST again, and a new generation builds
> exactly one new index. The answers are unchanged: the same declarations, the same call targets,
> the same ordering and the same omission of a builtin/function-value/undeclared target. The direct
> `Frontend` query still builds a temporary index, so its API and its tests are unchanged. No
> persistent cross-generation graph is written; the index lives in the session's memory and is
> released on a cancel or an input/options change. Section 5.20.3, D51 (which supersedes D35),
> T56.8.115 and W73 record it. No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 57 (draft) - rev 57 (2026-11-23): **per-source watched-file invalidation.** The
> server keeps, per project, the content hash of each real source file of that project's last
> completed front end (the persistent source cache). A `workspace/didChangeWatchedFiles` event now
> compares the file's bytes on disk with that cache: an event for unchanged bytes is a cache hit and
> schedules nothing, an event for a changed analyzed source schedules a reanalysis of that file's
> project only, and an event for a new or previously unread file schedules its folder's project (or
> the default project when the path is the default input). An event for a `.tn` file that has an open
> buffer is ignored (the buffer is the truth), and an unrelated file stays ignored. A
> `package.tn.json` or `build.tn` event schedules every registered project, because a manifest can
> change any of them. The generation, progress, pull and push contracts are unchanged; the refresh
> is still a full analysis of the selected project, because a per-file parse/type reuse remains a
> persistent-cache optimization (Section 11). Section 5.2.4/5.29.4, T56.8.114 and W72 record the
> contract. No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 56 (draft) - rev 56 (2026-11-23): **range-limited diagnostics.** The custom
> `typednative/diagnosticsInRange` request takes `{ textDocument: { uri }, range }` and returns
> `{ resultId, items }`: the published diagnostics of the document's project for that file whose
> UTF-16 range intersects the requested half-open range, with a cursor query selecting the
> containing diagnostics. It never re-runs the analysis; the result id is the project's publication
> generation (the same id the coordinated pull uses). An unknown/unopened file returns no items; a
> malformed or reversed range is `InvalidParams`. The capability is advertised in
> `experimental.typednative.diagnosticsInRange`. Section 5.5.10, D50, T56.8.113 and W71 record the
> contract. No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 55 (draft) - rev 55 (2026-11-23): **coordinated pull diagnostics.** A
> `textDocument/diagnostic` `full` report now carries `relatedDocuments` for the other files of the
> same project that have diagnostics in its last publication, each a `full` report with the same
> per-project `resultId`; the map is omitted when none is related, and another folder's diagnostics
> are never attached. The result id is the project's publication generation, so the document and
> its related files invalidate together. A request for another provider identifier is an empty
> `full` report. Section 5.5.5/5.5.9, D49, T56.8.112 and W70 record the contract. No language rule,
> diagnostic code, codegen or link change.
>
> **Revision:** 54 (draft) - rev 54 (2026-11-23): **simultaneous multi-root analysis.** Every
> registered workspace folder with a project input starts its own analysis at `initialize`, in its
> own worker thread and `Session`, with its own overlay and generation. Diagnostics are kept per
> project and merged for pull requests; publishing one folder replaces only that folder's files.
> Queries route by file (longest folder prefix, active folder for a dependency/standalone path,
> default project for untitled), so a query for an inactive folder is answered from its last
> completed analysis. `workspace/symbol` merges every project's ranked symbols, and a hierarchy
> data query tries each project. Adding a folder starts it; removing one drops its worker and clears
> its diagnostics. `workspace/diagnostic` scans every folder with the merged overlays. Section 5.22
> (with 5.1/5.3/5.5/5.9/5.19), D48, T56.8.111 and W69 record the contract. No language rule,
> diagnostic code, codegen or link change.
>
> **Revision:** 53 (draft) - rev 53 (2026-11-23): **untitled buffers.** A `didOpen` for an
> `untitled:` URI with the TypedNative language id is analyzed from its overlay text. The server
> assigns a virtual absolute `.tn` path under the system temporary directory and uses it for the
> session input, the overlay and the diagnostic keys; the path is never written. The project is
> virtual (`Project::new_virtual`), so it is a synthetic single-file package and a manifest above
> the virtual path is ignored. Every result maps back to the original `untitled:` URI (push/pull
> diagnostics, navigation, references, hierarchy, links, symbols, code actions and rename); a
> close discards the buffer, clears its diagnostics and falls back to the previous input. Section
> 5.33 (with 5.1/5.2), D47, T56.8.110 and W68 record the contract. No language rule, diagnostic
> code, codegen or link change.
>
> **Revision:** 52 (draft) - rev 52 (2026-11-23): **cooperative analysis cancellation.** A
> `window/workDoneProgress/cancel` notification whose token is `typednative/analysis` cancels the
> running analysis. The worker clears the request at the start of every generation; the parser,
> resolver and checker poll it at their top-level item loops and the semantic stage at its stage
> boundaries. A cancelled generation publishes no diagnostics, discards its front-end and semantic
> state, ends its progress token with the message `analysis cancelled`, and the server keeps
> serving; the next generation analyzes normally. A cancel after the token ended is ignored. The
> flag lives in `diag::cancel` because the notification is handled on the server thread while the
> analysis runs on the worker; the driver never sets it and the LSP worker serializes generations.
> Sections 5.9 and 5.30 are updated; T56.8.109, D46 and W67 are the case, decision and step. No
> language rule, diagnostic code, codegen or link change.
>
> **Revision:** 51 (draft) - rev 51 (2026-11-23): **overload-group call sites.** The checker records
> the selected member and the callee/method-name span of every explicit overload-group call (the
> `overload_calls`/`overload_call_spans` check data). The use index records it as
> `UseKind::OverloadCall`, so `references` and `documentHighlight` on a member include the group
> call that selected it, even though the text spells the group name. A member rename also replaces
> that call with the new member name when the call is in the member's own source file (the member
> name is in scope); a group call in another source is reference-only, because the group may be
> exported while the member is private and the name may not be imported. A group call that selected
> another member is never a reference to this one. Section 5.8.3, 5.16 and D45, T56.8.108 and W66
> record the contract. No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 50 (draft) - rev 50 (2026-11-23): **the full workspace diagnostic scan.** A
> `workspace/diagnostic` request now walks every `.tn` file under the registered workspace folders
> (skipping `node_modules`, `target`, `.git`, `.tn-generated` and `.vscode-test`, and loops), analyzes
> each folder's project input, then analyzes every remaining source as its own input. Every file under
> a workspace folder gets a report, including a clean file with no items; files whose previous result
> id equals the generation answer `unchanged` and the rest answer `full`. The scan is cached per
> generation, uses the current overlay/options and does not change the active project. Section
> 5.5.8, D44, T56.8.107 and W65 are the contract. No language rule, diagnostic code, codegen or link
> change.
>
> **Revision:** 49 (draft) - rev 49 (2026-11-23): **diagnostic code descriptions.** A published
> diagnostic whose compiler code has a written explanation carries
> `codeDescription.href = typednative-doc:/diagnostics/<CODE>`. The server answers the custom
> `typednative/explain` request `{ "code": "<CODE>" }` with the Markdown explanation, or `null` for a
> code with no entry, and the VS Code client registers a `typednative-doc` content provider that opens
> the text as Markdown. A code without an entry has no `codeDescription`, so a link is never dead.
> The text is the same one `tn explain <CODE>` prints (Phase 00 rev 5). Section 5.5.7, D43,
> T56.8.106 and W64 record the contract. No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 48 (draft) - rev 48 (2026-11-23): **the VS Code Test Explorer.** The extension
> registers a `TestController` (`typednative`, "TypedNative") and a default `Run` profile. Discovery is
> lexical over every `**/*.tn` file: a `@test` attribute immediately before a free function, with
> the optional `name = "..."` argument and the optional `trusted` modifier; comments, strings and
> other attributes are skipped, and the default display name is `<file-stem>::<function>` (the
> compiler's own name). A run executes one `tn test <file> --filter <display> --exact` process per
> selected test, captures its output in the `TypedNative Tests` channel and maps exit code 0 to
> passed, a nonzero exit to failed and a cancelled run to skipped; cancelling kills the child.
> Discovery refreshes on open/change/close, file create/change/delete and the Test Explorer refresh
> button. Section 5.32 is the contract; D41/D42, T56.8.105 and W63 are the decisions, case and step. The
> extension unit test is `node:test` over the pure discovery/argument module. No language rule,
> diagnostic code, codegen or link change.
>
> **Revision:** 47 (draft) - rev 47 (2026-11-23): **the cross-file visibility quick fix.** An E4305
> diagnostic whose "not exported" note names a private declaration offers one action: `internal `
> when the requesting file and the declaration are in the same package, `export ` otherwise,
> inserted before the declaration keyword (or before an `extern(ABI)` modifier) in the **declaration's
> own file**. This is the first quick fix that edits another file: `CodeActionCandidate` stays a flat
> list of span edits, the session groups them by real file, the server returns one `WorkspaceEdit`
> map, and a deferred `codeAction/resolve` preserves that whole map. The extension-method E4305, a
> synthetic/generated declaration and an item that cannot carry visibility contribute nothing.
> Section 5.15.1/5.15.9 are the contract; D40, T56.8.104 and W62 are the decision, case and step. No
> language rule, diagnostic code, codegen or link change.
>
> **Revision:** 46 (draft) - rev 46 (2026-11-23): **numeric inlay hints.** Inlay hints add the target
> of an implicit numeric widening (`as <type> ` before the converted expression, read from
> `CheckResult::numeric_coercions`) and the common result type of a binary `+`/`-`/`*`/`/`/`%` whose
> operand was widened (`": <type>"` at the end of the expression). A comparison shows the operand
> widening but no result hint; an expression the checker did not convert is quiet. Section 5.13 is
> the contract; T56.8.103 and W61 are the case and step. No language rule, diagnostic code, codegen
> or link change.
>
> **Revision:** 45 (draft) - rev 45 (2026-11-23): **moving a module rewrites its imports.** The server
> advertises `workspace.fileOperations.willRename` for `**/*.tn` files; `workspace/willRenameFiles`
> maps the moved file to its old/new module paths and rewrites the module prefix of every matching
> import (a named declaration keeps its trailing segment, an alias is untouched). Only real sources
> are edited; an unknown module, a destination outside the module root and a non-`.tn` file produce
> no edit. Section 5.31 is the contract; T56.8.102 and W60 are the case and step. No language rule,
> diagnostic code, codegen or link change.
>
> **Revision:** 44 (draft) - rev 44 (2026-11-23): **analysis progress and cancellation evidence.** With
> `window.workDoneProgress` the server creates the token `typednative/analysis` after `initialized`
> and reports `begin` (front end), `report` (semantic analysis) and `end` for each generation; a
> stale stage/final event never ends a newer analysis. The compiler worker remains synchronous, so a
> progress cancel does not interrupt it. Section 5.30 is the contract and Section 5.9.2 records the
> `$/cancelRequest` evidence: the stdio test cancels a hover queued behind a large analysis and
> receives `RequestCancelled`. T56.8.100/T56.8.101 and W59 are the cases and step. No language rule,
> diagnostic code, codegen or link change.
>
> **Revision:** 43 (draft) - rev 43 (2026-11-23): **generic angle-bracket spans.** `TypeSegment`
> carries `args_span` (the `<...>` delimiters the source wrote), the parser gives each half of a
> split `>>` its exact one-byte span, and the AST walk collects every type reference so the
> semantic-token layer can split a merged `>>` into one operator token per closing delimiter. A
> nested `Box<Box<i32>>` therefore produces separate `<`, `<`, `>` and `>` tokens. Sections 5.12.2
> and 11 are updated; T56.8.99 and W57 are the case and step. No language rule, diagnostic code,
> codegen or link change.
>
> **Revision:** 42 (draft) - rev 42 (2026-11-23): **semantic-token cache.** The session caches the
> full token list per `(generation, path)`; a second full request at one generation reuses it, a
> range request filters the cached list, and `analyze_frontend` (a new generation) clears the cache.
> Section 5.12.3 is updated; T56.8.98 and W56 are the case and step. No language rule, diagnostic
> code, codegen or link change.
>
> **Revision:** 41 (draft) - rev 41 (2026-11-23): **`codeAction/resolve`.** `codeActionProvider`
> advertises `resolveProvider: true`. A client that preserves `data` and resolves `edit` receives
> each quick fix without its edit and with `data: { uri, edits, preferred }`; `codeAction/resolve`
> fills the `WorkspaceEdit` (and `isPreferred`) and preserves `data`. Any other client still gets
> the eager edit, so the existing single-file fixes are unchanged. Section 5.15.1 and the
> capability list are updated; T56.8.97 and W55 are the case and step. No language rule, diagnostic
> code, codegen or link change.
>
> **Revision:** 40 (draft) - rev 40 (2026-11-23): **filtered watched files.** A
> `workspace/didChangeWatchedFiles` event schedules a new analysis only when it names a `.tn`
> source, `package.tn.json` or `build.tn`; an unrelated file is ignored, so a pull with the previous
> result id still answers `unchanged`. Section 5.2.4 is updated; T56.8.96 and W54 are the case and
> step. A relevant event is still a full reanalysis (per-file invalidation waits for the persistent
> cache). No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 39 (draft) - rev 39 (2026-11-23): **range formatting on a very large file.** Beyond
> the 4,000,000 line-count product the server keeps the common prefix and suffix and returns one
> coarse hunk for the changed middle instead of no edit, so a partial range always gets a correct
> edit. Section 5.18 is updated; T56.8.95 and W53 are the case and step. No language rule,
> diagnostic code, codegen or link change.
>
> **Revision:** 38 (draft) - rev 38 (2026-11-23): **diagnostic tags.** A W0302 (a discarded `Result`
> expression statement) is published with `DiagnosticTag.Unnecessary`; `Deprecated` has no source
> because the compiler has no deprecation diagnostic. Section 5.5.6 is the contract; T56.8.94 and W52
> are the case and step. No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 37 (draft) - rev 37 (2026-11-23): **live analysis settings and incremental sync.** The
> analysis switches are available as server command-line arguments (`--strict-memory`, `--no-gc`,
> `--partial-moves`, `--deny-unknown-attrs`, `--deny-trusted`, `--trusted-budget`, `--target-triple`,
> `--target-cpu`, `--target-feature`), as `initializationOptions` (`analysis.*` or flat keys) and from
> `workspace/didChangeConfiguration`; the VS Code settings are `typednative.analysis.*`, and a change
> reanalyzes without a restart. `textDocument/didChange` applies each ranged content change to the
> current buffer and the server declares incremental synchronization. Section 5.29 is the contract;
> T56.8.93 and W51 are the cases. No language rule, diagnostic code, codegen or link change.>
> **Revision:** 36 (draft) - rev 36 (2026-11-23): **module-alias rename and the standard-library
> reference.** Rename now accepts a module alias (`import lib as m;`): the alias declaration and
> every first segment of `m.Name`/`m.make()` recorded in `Resolution::module_alias_uses` are edited,
> and a use position resolves to the alias. A `references` answer may present a standard-library
> declaration as its `typednative-stdlib:/<module>` virtual document (rev 33), which resolves the
> older sentence that forbade it. Sections 5.8.4 and 5.16.1 are updated; T56.8.91/T56.8.92 and W50
> are the cases. No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 35 (draft) - rev 35 (2026-11-23): **the semantic-token contract.** The legend gains
> the modifiers `declaration`, `readonly`, `static`, `defaultLibrary` and `async`;
> `textDocument/semanticTokens/range` and `.../full/delta` replace the full-only answer, with a
> `resultId` and one prefix/suffix edit when the previous id matches. Tokens now cover the import-path
> segments (classified by the imported declaration), type-alias uses, module-alias uses, native
> members, type properties, structural-handle members and the compound-assignment operators. Section
> 5.12 is rewritten; T56.8.90 and W49 are the cases. No language rule, diagnostic code, codegen or
> link change.
>
> **Revision:** 34 (draft) - rev 34 (2026-11-23): **inlay labels and the client surface.** Inlay hints
> append an explicit `[read]`/`[write]`/`[move]` to the type or handle label, label a structural-loop
> binding (`type`/`field`/`item handle`) and type an unannotated closure parameter from the closure's
> recorded function type. The extension contributes the `package.tn.json` schema, snippets,
> `semanticTokenScopes`, a status bar, the `fmt`/`lint`/`explain` tasks, problem matchers and the
> `typednative.reanalyze` command; the server advertises `workspace/executeCommand` and applies the
> rename options on `workspace/didChangeConfiguration`. Sections 5.2, 5.13, 5.26 and 5.29 record the
> contract; T56.8.89 and W48 are the cases. No language rule, diagnostic code, codegen or link change.
>
> **Revision:** 33 (draft) - rev 33 (2026-11-22): **navigation, virtual standard-library documents,
> hover documentation and the signature-help gaps.** Go-to-definition in the embedded standard
> library now returns a read-only virtual document (`typednative-stdlib:/<module>`): the server
> answers `typednative/stdlibContent`, and the VS Code client registers a
> `TextDocumentContentProvider` for the scheme and marks the opened document as TypedNative.
> `textDocument/declaration` returns the single declaration site, and `textDocument/implementation`
> returns the implementers of an interface, the subclasses of a class and the connected
> interface/virtual declarations of a method. `typeHierarchyProvider` answers
> `textDocument/prepareTypeHierarchy`, `typeHierarchy/supertypes` and `typeHierarchy/subtypes`
> from the class/interface/conformance tables; because the pinned `lsp-types` 0.94.1 has no static
> capability field, the server registers the request dynamically after `initialized` with a
> `file`/`typednative` document selector. `textDocument/selectionRange` returns the word-to-file AST
> chain, and `textDocument/documentLink` links a C import header (source directory, `--c-include`
> roots, package `src`, package root) and a module import (loaded graph, package `src`/root `.tn`, or
> the virtual standard-library document). Hover documentation accepts a `/* ... */` block as well as
> a `//` run and, at a position with only a type, documents the nominal type's declaration.
> Signature help adds each declaration's and each builtin's documentation, substitutes the call's
> generic arguments into the selected label (including a generic method receiver), and answers for a
> function value (`g(1)` with `g: function(i32) -> i32`). T56.8.81-T56.8.88 are the cases and
> W46-W47 the steps. No language rule, diagnostic code, codegen or link change. CHANGELOG
> 2026-11-22.
>
> **Revision:** 32 (draft) - rev 32 (2026-11-22): **the remaining completion contexts.** The import
> position now handles group entries (`import a.{X, Y as Z}`): after `{` and after `,` it offers the
> module's exported names (excluding names already in the group), and after `as` it suggests the
> imported name as the alias; the same alias suggestion is used for `import m as |` and
> `import m.X as |`. An unresolved identifier gets auto-import candidates from loaded modules,
> root-package sources and the standard library, carrying an `import <module>.<name>;` edit in
> `additionalTextEdits`. New contexts: struct/class literal field names (`S { | }`, excluding fields
> already written), enum variants after a leading `.`/`is` and in a `match` arm pattern, type names
> after `:`/`->`/an unclosed `<...>`/`where`/`when`, and `@repr(...)` values and the `@abi(...)`
> `major` argument. Top-level `main`/`test` snippets use `insertTextFormat = Snippet`;
> `completionItem/resolve` is advertised and the request is answered. The provider triggers on `.`,
> `@` and `:`; the keyword lists add `else`/`of`/`in`/`move`/`read`/`write` and the declaration
> modifiers (`where`, `async`, `virtual`, `override`, `trusted`, `extern`, `meta`, `static`), with
> `read`/`write`/`move` after `let`/`for` and `function` after `virtual`/`override`. Module-member
> completion parses a multi-segment path (`core.cmp.`) backwards, including an import alias prefix.
> T56.8.72-T56.8.80 are the cases and W44-W45 the steps. No language rule, diagnostic code, codegen
> or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 31 (draft) - rev 31 (2026-11-22): **named-import export completion.** After
> `import alloc.array.` (or a typed segment such as `...Arr`) the server offers the declarations the
> module before the last dot exports: `Array`, `ArrayAccess`, ... with their kinds. The replacement
> range is only the segment after the last dot, so the candidate label is the declaration name and
> selecting it completes `import alloc.array.Array`; module-path candidates keep the whole path as
> their range. A loaded module answers from `ModuleGraph`'s `ExportMap`; a module the compilation has
> not reached (a standard-library module or an unimported package source) is parsed on demand, and its
> `export` declarations and `export import` re-exports are offered (`internal` and module-local ones
> are not). Item-level `when`/`for type` bodies are scanned conservatively. Group imports (`{...}`),
> aliases and auto-import remain deferred. T56.8.71 is the case and W43 the step. No language rule,
> diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 30 (draft) - rev 30 (2026-11-22): **diagnostic text parity over the whole corpus.**
> A child note with a source span becomes a `relatedInformation` entry whose message is the compiler's
> own text (`note[N0000]: ...`, `performance note[P1900]: ...`); a child note without a span is
> appended to the message as a new line in the same form. Severity, code, message and anchor of every
> published diagnostic match the compiler's diagnostic tree, and the whole `tests/**/*.tn` corpus is
> the parity case. The analysis worker runs on the compiler's 256 MiB stack: the 33-level owned chain
> (`tests/drop/deep_owned_chain.tn`, A16-03) used to terminate the server with a stack overflow. The
> corpus sweep also found the E2603 cycle anchor depending on hash order; `check_inheritance` now
> starts in source order, so the editor's two analyses agree with each other and with the compiler.
> T56.8.67-T56.8.70 are the cases and W40-W42 the steps. No language rule, diagnostic code, codegen
> or link step changes. CHANGELOG 2026-11-22.
>
> **Revision:** 29 (draft) - rev 29 (2026-11-22): **import completion, import hover and the active
> file.** Completion adds the import position: every standard-library module path, the modules the
> compilation loaded and every `.tn` source under the root package's `src`, filtered by the typed path
> prefix, with the whole path after `import` as the replacement range. Hover on an import path answers
> `module core.cmp` (with a standard-library/imported-module description) or
> `import alloc.array.Array` (an imported declaration). Section 5.27 makes the opened/edited `.tn`
> file the analysis input so an unimported module gets its own missing-import diagnostics; closing it
> falls back to the most recent open file, then the active folder's project input. T56.8.67/T56.8.68
> are the cases and W40 is the step. A named import's exported names after a full module path and
> auto-import remain deferred. No language rule, diagnostic, codegen or link change. CHANGELOG
> 2026-11-22.
>
> **Revision:** 28 (draft) - rev 28 (2026-11-22): **typed-expression coverage, faithful type text and
> builtins.** `type_at` indexes every typed expression span (literals, operators, indexes, tuple
> elements, vector components/swizzles, range bounds and call results), so hover and chained member
> completion work after `)`, `]`, `v.xy` and `foo(x).`; the shared type text names nominal types inside
> `Func`, `Range*`, `TypeSet`, `Pack*`, `Vector`, `Matrix`, `Simd` and `Mask`; the native member table
> adds vector components and two-component swizzles, tuple elements and range bounds; the prelude
> builtins carry a signature and description in hover/completion/signature help; and a semantic-token keyword spelling
> that resolves to a name is classified as that name. Section 5.6/5.12/5.14 state the contract,
> T56.8.63-T56.8.66 are the cases and W39 is the step. The VS Code grammar fixes `module-paths`
> (import paths only), removes interpolation from plain double-quoted strings, balances nested template
> interpolation, drops the numeric suffixes/`.5` and `++` the lexer does not accept, and the language
> configuration adds block comments and `//` continuation. No language rule, diagnostic, codegen or link
> change. CHANGELOG 2026-11-22.
>
> **Revision:** 27 (draft) - rev 27 (2026-11-22): **code lenses and VS Code tasks.** Section 5.25
> adds a lexical `textDocument/codeLens` ("Run test" on `@test` functions, "Run" on `main`);
> Section 5.26 adds the extension's `typednative` task definition and provider, the
> `typednative.tn.path` setting and the lens commands. D39 records the decision, T56.8.61/T56.8.62
> are the cases and W38 is the step.
>
> **Revision:** 26 (draft) - rev 26 (2026-11-22): **folding ranges and go to type definition.**
> Section 5.23 adds `textDocument/typeDefinition` (the nominal type of the expression or binding at
> the position, looking through optionals, slices, arrays, pointers, tuples and `Result`); Section
> 5.24 adds `textDocument/foldingRange`, a lexical answer (bracket pairs, comment and import runs)
> that does not need a coherent front end. D38 records the decision, T56.8.59/T56.8.60 are the
> cases and W37 is the step.
>
> **Revision:** 25 (draft) - rev 25 (2026-11-22): **native members, type receivers and attributes.**
> Hover now answers for a compiler-builtin value member (`string.len`, `Slice.tail`, `TypeSet`, raw
> pointers, `Pinned`, `RawColumn`, `distinct`, `Result.map_error`, `Atomic`, `Shared`), a type-level
> member (`T.typeid()`, `T.Size`, the meta queries) and a declaration attribute; a builtin whose
> `name_span` does not spell its name reports no declaration line/documentation, a parameter
> declaration reports its type and its own line, and a local declaration reports its type.
> Completion extends the member position with the native value members and adds the type-receiver
> position (associated functions, enum variants, type members/properties) and the attribute position
> after `@`. Section 5.6/5.14 state the contract, T56.8.55-T56.8.58 are the cases, W36 is the step
> and Section 11 updates the deferred list. No language rule, diagnostic, codegen or link change.
> CHANGELOG 2026-11-22.
>
> **Revision:** 24 (draft) - rev 24 (2026-11-22): **the package carries its runtime dependencies.**
> `tsc` leaves `require("vscode-languageclient/node")` in `out/extension.js`, and
> `vsce package --no-dependencies` omitted it, so an installed `.vsix` threw
> `Cannot find module 'vscode-languageclient/node'` before `activate` ran: no command was
> registered (`command 'typednative.restartServer' not found`) and `typednative.server.path` had no
> effect. Section 5.21.1 now packages the production dependencies (no `--no-dependencies`) and
> verifies the produced archive; `scripts/verify-package.mjs` fails when the compiled client, its
> runtime dependency or the platform server is missing. T56.8.54 is the case and W35 the step. No
> language rule, diagnostic, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 23 (draft) - rev 23 (2026-11-22): **multi-root workspaces.** The server advertises
> `workspace.workspaceFolders.supported = true` with change notifications, registers every
> `workspaceFolders` entry at `initialize` with its project input (the standard entry points, else
> the single `.tn` file), and watches `workspace/didChangeWorkspaceFolders`. The first folder (or
> the `input` initialization option) is the active project; opening, editing or saving a file under
> another registered folder switches the analyzed project to that folder's input and the next
> analysis replaces the previous diagnostics. Removing the active folder falls back to the first
> remaining one; an added folder gets its input. One project is analyzed at a time (simultaneous
> per-folder compilations are deferred). Section 5.22 states the contract, D37 records the
> active-project decision, T56.8.53 is the case, W34 is the implementation step and Section 11
> records the boundary. No language rule, diagnostic, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 22 (draft) - rev 22 (2026-11-22): **packaged `.vsix` with a bundled server.**
> `editors/vscode` gains `npm run package`: it compiles the client, copies the release
> `typednative-lsp` into `server/<platform>-<arch>/` and runs `vsce package --no-dependencies
> --allow-missing-repository --skip-license`, producing `typednative-<version>.vsix`. When
> `typednative.server.path` is the default `typednative-lsp`, the extension prefers the bundled
> binary for its own `process.platform`/`process.arch` and falls back to the configured name
> (`PATH`); a configured path always wins. A `.vsix` contains one platform's server and no binary or
> `.vsix` is committed. Section 5.21 states the package contract, D36 records the
> bundled-when-default decision, T56.8.52 is the case, W33 is the implementation step and Section 11
> records the boundary. No language rule, diagnostic, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 21 (draft) - rev 21 (2026-11-22): **call hierarchy.** The server advertises
> `callHierarchyProvider` and answers `textDocument/prepareCallHierarchy`,
> `callHierarchy/incomingCalls` and `callHierarchy/outgoingCalls`. A function or method declaration
> yields one item (`Function`/`Method`, the whole declaration and the identifier selection); the
> callers/callees are the call expressions whose checker-selected target is the definition, with one
> item per caller/callee and the call spans as `fromRanges`. The target selection is the same one
> signature help uses, including a dynamic interface/bound/default call's contract declaration (the
> checker's `method_use_defs` is now query data; no language rule changes). A target with no
> declaration (a builtin or a function value) is omitted. Section 5.20 states the contract, D35
> records the AST-walk/no-second-index decision, T56.8.51 is the case, W32 is the implementation step
> and Section 11 records the boundaries. CHANGELOG 2026-11-22.
>
> **Revision:** 20 (draft) - rev 20 (2026-11-22): **pull diagnostics.** The server advertises
> `diagnosticProvider` (`identifier = "typednative"`, `interFileDependencies = true`,
> `workspaceDiagnostics = true`) and answers `textDocument/diagnostic` and `workspace/diagnostic`
> from the latest completed analysis. A document report is `full` with the same items the push
> published and a `resultId` that is the analysis generation; the same `previousResultId` is answered
> `unchanged`. A workspace report lists every analyzed file (`full`, or `unchanged` when the client
> carries the same generation); an unknown file is an empty `full` report. The push remains for
> clients that do not pull. Section 5.5 states the contract, D34 records the push/pull decision,
> T56.8.50 is the case, W31 is the implementation step and Section 11 records the boundary. No
> language rule, diagnostic code, codegen or link step changes. CHANGELOG 2026-11-22.
>
> **Revision:** 19 (draft) - rev 19 (2026-11-22): **range formatting and `FormattingOptions`.**
> `textDocument/rangeFormatting` is advertised. Both formatting requests format the whole buffer
> through the compiler's formatter, then a range request returns only the line hunks that intersect
> the requested range (the whole-document request keeps its single edit). The editor's
> `FormattingOptions` is applied without changing the canonical style: the default (4 spaces, final
> newline) is byte-identical to `tn fmt`, `insertSpaces: false`/`tabSize: N` re-render each whole
> 4-space indentation level as a tab or N spaces, `insert_final_newline: false` drops the final
> newline, and `trim_final_newlines` collapses extra trailing newlines. `trim_trailing_whitespace`
> cannot reintroduce whitespace the formatter removed. The API is
> `analysis::format_source_with_options`; Section 5.18 states the behavior, D33 records the
> range/options decision, T56.8.48/T56.8.49 are the cases, W30 is the implementation step and
> Section 11 records the boundaries. No language rule, diagnostic code, codegen or link step
> changes. CHANGELOG 2026-11-22.
>
> **Revision:** 18 (draft) - rev 18 (2026-11-22): **outside-root rename opt-in and shared-implementer split.**
> Two rename behaviors become opt-in through `initializationOptions` (and the corresponding VS Code
> settings), both defaulting off. `renameOutsideRootPackage` lets a rename edit a dependency
> package's real source files; the root-package refusals are skipped, while a synthetic/generated
> source (the embedded standard library) is still refused. `renameSplitSharedImplementers` makes a
> rename of an interface contract whose component contains unrelated same-name interfaces split the
> component: the selected interface and its related hierarchy are renamed, and an implementer method
> that also fills an unrelated interface is duplicated (the original keeps the old name for the
> other side, the copy takes the new name for the selected side). A rename selected on the shared
> implementer itself is refused as ambiguous, and `prepareRename` shares that refusal. A virtual
> shared implementer and a recursive one are refused. Sections 5.8.3/5.8.5/5.8.7 state the two
> behaviors, D32 records the opt-in/split decision, T56.8.46/T56.8.47 are the cases, W29 is the
> implementation step and Section 11 records the boundaries. No language rule, diagnostic code,
> codegen or link step changes. CHANGELOG 2026-11-22.
>
> **Revision:** 17 (draft) - rev 17 (2026-11-22): **fuzzy/camel-case workspace-symbol ranking.**
> `workspace/symbol` no longer filters by case-insensitive substring: the query is a
> case-insensitive fuzzy match - a character may be skipped, and a match at a word boundary (the
> first character, after `_`, or at a camel-case hump) ranks above a substring. The classes are
> exact, prefix, word-boundary run/abbreviation, substring and gap-tolerant subsequence, in that
> order; ties prefer fewer skipped characters, then a shorter name, then path/position, and a query
> with an absent or out-of-order character returns nothing. An empty query keeps every declaration
> in path/position order. The match is still a projection of the existing outline: no second index
> and no compiler state. Section 5.19 states the match/rank rule, D25 records the projection-plus-
> ranking decision, T56.8.45 is the case, W28 is the implementation step and Section 11 records the
> boundary. No language rule, diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 16 (draft) - rev 16 (2026-11-22): **parameter/call-site and `for`/`match` inlay hints.**
> `textDocument/inlayHint` now also reports the declared parameter name before each explicit call
> argument (`Parameter`, label `<name>: `) and the resolved type of a non-destructuring `for`
> element/index binding and of a `match`/`if let`/`while let` pattern binding (`Type`, label
> `": <type>"` at the end of the binding name). A parameter hint is offered only when the checker
> selected a declaration with recorded parameter names (`fn_sigs`/`fn_param_defs`); a method's
> receiver is not an explicit argument, and an argument whose source text already spells the
> parameter name gets no hint. The `for` and pattern binding types are recorded by the checker on
> the statement/pattern node as query data; no language rule, diagnostic code, codegen or link step
> changes. Section 5.13 states the three hint kinds, D31 records the call-site/binding decision,
> T56.8.44 is the case, W27 is the implementation step and Section 11 records the boundaries.
> CHANGELOG 2026-11-22.
>
> **Revision:** 15 (draft) - rev 15 (2026-11-22): **coarse references and access-mode highlights.**
> `textDocument/references` now reports a coarse use (`exact = false`) at its enclosing node's span
> as well as the exact uses; when the same node has both records, the exact one wins so the
> occurrence is not listed twice. `textDocument/documentHighlight` keeps the same set restricted to
> the requested file: the declaration is `Text`, a value/field/storage use is `Write` when its node
> is a plain or compound assignment target and `Read` otherwise, and a method/type/variant/const use
> is `Text`. The assignment-target set is query-layer AST data; no compiler analysis, language rule
> or diagnostic changes. Section 5.16 states both sets, D30 records the exact-preferred/access-mode
> decision, T56.8.43 is the case, W26 is the implementation step and Section 11 records the
> boundaries. CHANGELOG 2026-11-22.
>
> **Revision:** 14 (draft) - rev 14 (2026-11-22): **hover documentation, shared type text and overload
> candidates.** Hover appends the contiguous `//` documentation block immediately above the
> declaration (markers stripped; an attribute line is skipped; a blank line, a `//@`/`//~` directive,
> a block comment or a code line ends it). The type text is now one shared nominal-aware rendering
> used by hover, completion details, inlay hints and signature help, so a nominal `Point` is named
> rather than shown as its kind. Signature help lists the candidate signatures of the overload group
> containing the checker-selected member, in group order, with `activeSignature` selecting that
> member; a non-overload call has one candidate. The selected label/parameter pair is retained for
> clients that read one signature. Section 5.6 states hover documentation and the shared type text,
> Sections 5.13/5.14.2 use the shared text, Section 5.17 states the candidate list, D29 records the
> shared-text/candidate decision, T56.8.41/T56.8.42 are the cases, W25 is the implementation step and
> Section 11 records the boundaries. No language rule, diagnostic code, codegen or link change.
> CHANGELOG 2026-11-22.
>
> **Revision:** 13 (draft) - rev 13 (2026-11-22): **module-member completion.** In member position, a
> receiver that is not a value but names a module (a module import, a module alias, or a root-level
> module path loaded by the compilation) offers that module's exported declarations from
> `ModuleGraph`'s `ExportMap`: a type with its kind, a function/overload group as `Function`, a
> const/global as `Constant`/`Variable`, and so on. A named-declaration import (`import lib.Name;`)
> is not a module namespace and contributes nothing, and a local value that shadows the module name
> still wins through `type_at`. The member list is name-sorted with the normal completion rank and
> the replacement range is the typed prefix after the dot. A multi-segment fully-qualified module
> path (`a.b.`) is not parsed backwards in v1. Section 5.14.1 states the module receiver, Section
> 5.14.2 removes the old deferral, D28 records the projection decision, T56.8.40 is the case, W24 is
> the implementation step and Section 11 records the boundaries. No language rule, diagnostic code,
> codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 12 (draft) - rev 12 (2026-11-22): **rename across an interface/virtual slot.** A
> method that fills a slot is no longer refused; the rename edits the whole connected slot component:
> the selected method, the same-name contract/default methods of the interface and its
> super-interfaces, every type method that implements one of those interfaces, every interface such a
> method fills (one method can fill several same-name interfaces), and every virtual/override method
> in the selected class's vtable slot. A plain method stays an ordinary declaration. A dynamic call
> through an interface value or a `T: I` bound is recorded as an exact use of the contract/default
> declaration, so its call site is edited; a concrete call is a use of the concrete method. The edit
> is all-or-nothing and refused when any component declaration or use is outside the root package
> (e.g. an implementer of a standard-library interface) or part of an external ABI. Sections
> 5.8.1/5.8.3 state the component, Section 5.8.7 shares the refusal, D27 records the decision,
> T56.8.39 is the case, W23 is the implementation step and Section 11 records the boundaries. No
> language rule, diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 11 (draft) - rev 11 (2026-11-22): **method, type-alias and overload rename.** Rename
> adds `Method`, `OverloadGroup` and a module-local `type` alias to its categories. A plain inherent,
> extension or associated method renames like a function; a method that fills an interface or virtual
> slot (an interface contract or default, a `virtual`/`override` method, or a method of a type that
> `implements` an interface with the same name) is refused until slot identity exists, so a rename can
> never update one declaration of a slot and leave the others. An overload-group rename edits the
> group declaration and its calls; a member rename edits the member declaration, its direct uses and
> the member-list identifier of every group that contains it. A `type` alias is not a `Def`: the
> declaration is read from the AST and the uses from `Resolution::type_alias_uses`, in the alias's own
> source only because an alias is module-local. At a required interface method's declaration the
> method wins over the synthetic `Self` generic parameter that shares its name span. Section 5.8
> states the edit sets, Section 5.8.7 shares the new refusal with `prepareRename`, D26 records the
> identity boundary, T56.8.38 is the case, W22 is the implementation step and Section 11 records the
> boundaries. No language rule, diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 10 (draft) - rev 10 (2026-11-22): **workspace symbols.** `workspace/symbol` flattens
> the declaration outline of every real source file in the compilation and returns the declarations
> whose name contains the query case-insensitively (an empty query returns all), sorted by path and
> position, each with its kind, exact identifier range and nearest parent as `containerName`. The
> answer is a projection of `document_symbols`, not a second index; synthetic and generated sources
> are not reported; there is no `workspaceSymbol/resolve` and no fuzzy/camel-case ranking. Section 2
> moves workspace symbols into the contract, P56.4.2/P56.4.3 advertise the capability and the
> method, P56.4.4 adds `Frontend::workspace_symbols`, Section 5.19 specifies them, D25 records the
> decision, T56.8.37 is the case, W21 is the implementation step and Section 11 records the
> boundaries. No language rule, diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 9 (draft) - rev 9 (2026-11-22): **formatting.** `textDocument/formatting` formats the
> buffer text (the unsaved overlay when present) through the compiler's formatter, so `tn fmt` and
> the editor produce the same canonical text and preserve every comment and `//@`/`//~` directive.
> The result is one edit replacing the whole document, or no edit when the text is already canonical;
> a file the parser rejects is not formatted and no edit is returned. Range formatting is not
> advertised. Section 2 moves formatting into the contract, P56.4.2/P56.4.3 advertise the capability
> and the method, P56.4.4 adds `analysis::format_source`, Section 5.18 specifies them, D24 records
> the decision, T56.8.36 is the case, W20 is the implementation step and Section 11 records the
> boundaries. No language rule, diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 8 (draft) - rev 8 (2026-11-22): **signature help.** `textDocument/signatureHelp`
> answers for the innermost call whose parentheses contain the position. The declaration is the one
> the checker selected (a method, a UFCS tier-3 free function, the selected overload member, or the
> path's function); the label is `function <name>(<parameter>, ...): <return>` with the declared
> parameter names and types, `write`/`move` spelled, nominal types named from the definition table
> and a method's receiver omitted. `activeParameter` follows the argument the cursor is on, clamped
> to the last declared parameter. One selected signature is returned; candidate overloads, a
> parameter-name/call-site hint and documentation are not. A position outside the parentheses, a
> call with no resolved declaration or no recorded signature, and an incoherent front end return
> `null`. Section 2 moves signature help out of scope and into the contract,
> P56.4.2/P56.4.3 advertise the capability and the method, Section 5.17 specifies them, D23 records
> the decision, T56.8.35 is the case, W19 is the implementation step and Section 11 records the
> boundaries. No language rule, diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 7 (draft) - rev 7 (2026-11-22): **references and document highlights.** Two new
> queries answer from the existing use index. `textDocument/references` resolves the definition at
> the position and reports every identifier-exact use in a real source file, including uses bound
> through an explicit import alias, and includes the declaration only when the client asks for it.
> `textDocument/documentHighlight` reports the declaration plus the exact uses in the requested file
> only. Both are sorted and deduplicated, generation-gated, and add no analysis query or compiler
> state; a coarse use, a synthetic/generated source and a position with no definition contribute
> nothing. Highlights are all `Text` because the use index records the definition named, not the
> access mode. Section 2 moves both out of scope and into the contract, P56.4.2/P56.4.3 advertise
> the capabilities and the two methods, Section 5.16 specifies them, D22 records the decision,
> T56.8.33/T56.8.34 are the cases, W18 is the implementation step and Section 11 records the
> boundaries. No language rule, diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 6 (draft) - rev 6 (2026-11-22): **method completion after `.`.** Member completion
> keeps its receiver/context detection and adds methods beside the fields: a struct or class offers
> its inherent and `implements` methods, inherited class methods, default methods of implemented
> interfaces and the extension methods whose block is active at the completed source; an interface
> value offers its contract methods (own and super-interfaces) and active interface extensions; a
> type parameter offers the contract methods of its bounds; a primitive scalar offers its
> `implements` and active extension methods; `string`, `Slice<T>`, `[T]` and `[T; N]` offer the
> compiler-builtin methods (`len`, `is_empty`, `clone`, `tail` as applicable). Associated functions
> are not offered and an inactive extension pack contributes nothing. Method details are the
> declared signature with the receiver omitted; the candidate kind is `Method`, fields rank first
> and names are deduplicated. Module-member completion and the remaining compiler-builtin methods
> stay deferred. D21 records the boundary, T56.8.17 is rewritten and T56.8.32 added, W17 is the
> implementation step and Section 11 drops the method-completion deferral. No language rule,
> diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 5 (draft) - rev 5 (2026-11-22): **`prepareRename`.** Section 5.8.7 advertises
> `renameProvider.prepareProvider`: a renameable position returns its exact identifier span and
> current text as `RangeWithPlaceholder`, a position with no declaration or import alias returns
> `null`, and a recognized refusal keeps the same `InvalidRequest` message as `rename` (an
> unsupported category, an `extern`/ABI name, the root `main`, an edit outside the root package, a
> non-exact use or a synthetic source). Prepare does not validate a new name; `rename` remains
> authoritative, and both queries share one target resolution (prepare accepts exactly the positions
> rename accepts). Section 2 no longer lists `prepareRename` as out of scope, D20 records the change,
> T56.8.29 is corrected, T56.8.30/T56.8.31 are added and W16 is the implementation step. No language
> rule, diagnostic code, codegen or link change. CHANGELOG 2026-11-22.
>
> **Revision:** 4 (draft) - rev 4 (2026-11-21): **F3 implemented; test-plan corrections.** The
> implementation lands W12-W15 (the AST spans, `UseSite.via_alias` and the exact member uses of
> Phases 01 rev 25 / 02 rev 9; `Frontend::rename_plan` and the LSP mapping; `Frontend::code_actions`
> and `codeActionProvider`). Three test-plan rows still described the rev 2 boundary and are
> corrected: T56.8.6 and T56.8.12 now state the rev 3 behavior (a field/type/function/import rename
> is supported and a cross-module rename inside the root package edits every file), and T56.8.21
> records that a routine used as a value is **E4924** unless it is `extern`, so the `Fn` category is
> exercised by its calls. No normative rule changes. CHANGELOG 2026-11-21.
>
> **Revision:** 3 (draft) - rev 3 (F3, 2026-11-21): **broad rename and code actions.** Rename
> covers fields, struct/class/enum/interface/distinct types, enum variants, free functions, consts,
> globals, generic parameters, local statics and import aliases, across the modules of the root
> package. The edit set is the declaration's exact `name_span`, every exact `UseSite` and the import
> path segments that name a renamed declaration; there is no textual search. A declaration rename
> leaves an explicit import alias and its uses untouched; an alias rename edits the alias and the
> uses bound through it (Phase 02 rev 9's `UseSite.via_alias`). Methods, type aliases, overload
> groups and members, predicates, build inputs, builtins, `extern(...)` functions and the root
> `main` are refused; a declaration or use outside the root package (stdlib, dependency, generated)
> or a non-exact use refuses the whole all-or-nothing edit. Six quick fixes are specified over the
> existing diagnostics: import a missing name (E0201), qualify it with an already-imported module
> (E0201), add the `write` mark (W1101), remove the leading dot of a compiler-known
> optional/Result pattern (E4614), discard a `Result` explicitly (W0302), and replace an unknown
> attribute with the compiler's suggestion (W3201). Rev 47 adds the E4305 visibility fix, which
> edits the private declaration in its own source (Section 5.15.9). Phase 01 rev 25 adds the exact member spans and
> Phase 02 rev 9 adds the alias-aware use flag and the exact member uses. No language rule,
> diagnostic code, codegen or link change. CHANGELOG 2026-11-21.
>
> **Revision:** 2 (draft) - rev 2 (2026-11-21): document symbols, semantic tokens, inlay hints and
> completion (F2), with the capabilities, encodings and deferrals of Sections 5.11-5.14.
>
> **Revision:** 1 (draft) - rev 1 (2026-11-21): the v1 LSP contract (stdio, staged diagnostics,
> overlay, UTF-16 positions, hover, goto-definition, rename of locals/parameters), the VS Code
> client and the `crates/analysis` API.

---

## 0. Revision history

The normative revision notes are above; the implementation history, tests and gates are in
[`docs/status/phase-56.md`](../status/phase-56.md). Rev 3 specified F3; rev 4 records its
implementation and corrects the test-plan rows that still described the rev 2 boundary. Rev 5 adds
`prepareRename` (Section 5.8.7); rev 6 adds method completion after `.` (Section 5.14); rev 7 adds
references and document highlights (Section 5.16); rev 8 adds signature help (Section 5.17); rev 9
adds formatting (Section 5.18); rev 10 adds workspace symbols (Section 5.19); rev 11 adds method,
type-alias and overload rename (Section 5.8); rev 12 follows an interface/virtual slot across its
declarations (Section 5.8); rev 13 adds module-member completion (Section 5.14); rev 14 adds hover
documentation, shared type text and overload candidates (Sections 5.6, 5.17); rev 15 reports coarse
references and classifies highlight access (Section 5.16). Revs 16-56 (2026-11-22/23) are recorded in
the banner and the status file; they add the remaining completion contexts, navigation, editor
settings, the token range/delta, the rename/reference extensions, quick fixes, diagnostic
explanations, the workspace scan, cooperative cancellation, untitled buffers, simultaneous
multi-root analysis, coordinated pull diagnostics and the range-limited request (Sections
5.5-5.33).

---

## 1. Objective

Give TypedNative a usable editor experience without changing the language. A language server speaks
LSP over stdio and answers, for a TypedNative project, the four v1 questions: *what is wrong*, *what is
this name*, *where is it declared*, and *rename this name*. The server is built on the
same semantic pipeline as `tn check`, so the editor and the command line cannot disagree about a
program's diagnostics.


This phase owns the **editor-side contract only**. It defines no syntax, type rule, runtime behaviour,
compiler diagnostic code, code generation or link step. Rev 1 adopted the v1 features (diagnostics,
hover, goto-definition and rename of locals/parameters); rev 2 adopts F2 (document symbols, semantic
tokens, inlay hints and completion); rev 3 specifies F3 (broad rename and code actions); rev 5 adds
`prepareRename` for the same rename targets; rev 6 adds method completion after `.`; rev 7 adds
references and document highlights; rev 8 adds signature help; rev 9 adds formatting; rev 10 adds
workspace symbols; rev 11 adds method, type-alias and overload rename; rev 12 follows an
interface/virtual slot across its declarations; rev 13 adds module-member completion; rev 14 adds
hover documentation, shared type text and overload candidates; rev 15 reports coarse references and
classifies highlight access. The visual debugger/DAP, the REPL and the playground remain separate
designs.

## 2. Scope

**In scope**

<a id="P56.2.1"></a>

- LSP over stdio with full document synchronization. Rev 1 defines diagnostics, hover,
  goto-definition and rename of locals and parameters; rev 2 adds document symbols, semantic tokens,
  inlay hints and completion (F2); rev 3 adds broad rename and code actions (F3); rev 5 adds
  `prepareRename` for those rename targets; rev 6 adds method completion after `.` to the completion
  query; rev 7 adds references and document highlights; rev 8 adds signature help; rev 9 adds
  formatting; rev 10 adds workspace symbols; rev 11 adds method, type-alias and overload rename;
  rev 12 follows an interface/virtual slot across its declarations; rev 13 adds module-member
  completion; rev 14 adds hover documentation, shared type text and overload candidates; rev 15
  reports coarse references and classifies highlight access; rev 33 adds declaration/implementation,
  type hierarchy, selection ranges, document links and the read-only virtual standard-library
  document, and completes hover/signature-help documentation.

<a id="P56.2.2"></a>

- An overlay for unsaved `.tn` buffers, including the root input and discovered modules.

<a id="P56.2.3"></a>

- Staged analysis: front-end diagnostics and queries are published before the semantic analyses
  finish; a newer edit invalidates older results.

<a id="P56.2.4"></a>

- A VS Code client (`editors/vscode`) with the language id, TextMate grammar, language
  configuration, server path/arguments configuration and restart/show-output commands.

<a id="P56.2.5"></a>

- A separate `tools/` Cargo workspace. The compiler workspace remains zero-dependency and excludes
  `tools`; `tools/lsp` depends on the compiler only through the `analysis` API.

**Out of scope**

<a id="P56.2.6"></a>

- No language-semantic change. The phase adds no keyword, type rule, ownership rule or runtime
  behaviour, and no new compiler diagnostic code.
- No code generation, link, build-action execution or C toolchain invocation in the server. `import c`
  is the in-process Phase 49C translator, exactly as in `tn check`.
- The compiler-builtin methods not listed in Section 5.14 stay deferred (rev 6); a multi-segment
  fully-qualified module path is not parsed backwards for module-member completion (rev 13). The
  rev 16 inlay hints, rev 17 workspace-symbol ranking, rev 18 rename opt-ins, rev 19 range
  formatting/`FormattingOptions`, rev 33 signature-help documentation, rev 34 inlay labels and
  extension assets, rev 35 semantic-token modifiers/range/delta and rev 36/37 rename/settings/sync
  slices are delivered.
- No source-level debugger: rev 59 adds a launch-only `typednative` debug configuration (Section
  5.34), but breakpoints, stepping, variables, attach, REPL, playground and a full DAP debugger
  remain separate designs. The DAP design is `docs/design/source-level-debugger.md` (draft,
  2026-11-23), blocked on the owner's engine decision (native debugger, instrumented runtime or
  interpreter); no DAP server exists yet.
- `untitled:` and every other non-local URI are virtual documents (Section 5.39, rev 67); a remote
  document is a virtual single-file project, and remote sibling imports/workspace enumeration are
  not implemented.
- Every registered workspace folder is analyzed by its own session (rev 54), concurrently; a
  synthetic multi-root is no longer switched one folder at a time. Remote workspace roots are
  accepted but not enumerated (Section 5.39).
- No CI change. The gates are manual (Phase 00 rev 4).

## 3. Data model

<a id="P56.3.1"></a>

The server exchanges protocol data with a **project** and an **overlay**; it never exposes compiler
arenas to the client.

```text
ProjectRoot   = File(path) | Directory(path)
ProjectInput  = path                  // the compilation root given to analysis
OverlayEntry  = { path, text }        // an unsaved .tn buffer
Generation    = u64                   // monotonic, incremented on every edit/close/save

Position      = { line: u32, character: u32 }   // 0-based line, UTF-16 character
Range         = { start: Position, end: Position }
Location      = { path, range }
TextEdit      = { range, new_text }
WorkspaceEdit = { changes: path -> [TextEdit] }

LspDiagnostic = { range, severity, code, message, source, related: [Location] }
HoverAnswer   = { contents: markup, range: Range? }
```

<a id="P56.3.2"></a>

The analysis-side types are the ones `crates/analysis` exposes: `Project`, `Frontend`, `Semantic`,
`AnalysisOptions`, `Overlay`, `Hover`, and the `Span`/`SourceId`/`SourceMap`/`Diagnostic`/`UseSite`/
`DefKind` vocabulary. `DefId` and `TyId` are valid only inside one front-end snapshot; they are never
stored in persistent server state or sent to the client.

<a id="P56.3.3"></a>

A **generation** identifies one analysis run. Every protocol result that depends on analysis carries
the generation it was computed from; a result from an older generation is discarded.

## 4. Interfaces

<a id="P56.4.1"></a>

The server is a single binary, `typednative-lsp`, started by the client. It reads JSON-RPC from
stdin and writes JSON-RPC to stdout using the LSP framing. Logs and traces go to stderr or the
client's log channel, never into the JSON-RPC stream.

<a id="P56.4.2"></a>

`initialize` advertises exactly:

- `textDocumentSync = { openClose: true, change: Full, save: { includeText: true } }`;
- `hoverProvider = true`;
- `definitionProvider = true`;
- rev 7: `referencesProvider = true`;
- rev 7: `documentHighlightProvider = true`;
- rev 8: `signatureHelpProvider = { triggerCharacters: [ "(", "," ], retriggerCharacters: [ "," ] }`;
- rev 9: `documentFormattingProvider = true`;
- rev 10: `workspaceSymbolProvider = true` (no resolve);
- `renameProvider = true` (rev 5: `prepareProvider` is true);
- `positionEncoding = utf-16`;
- rev 2: `documentSymbolProvider = true`;
- rev 35: `semanticTokensProvider = { legend (19 types, 5 modifiers), full: { delta: true }, range: true }`;
- rev 2: `inlayHintProvider = true`;
- rev 2: `completionProvider = { triggerCharacters: [ ".", "@", ":" ], resolveProvider: true }`;
- rev 3: `codeActionProvider = { codeActionKinds: [ QuickFix ], resolveProvider: true }` (rev 41 adds the resolve flow; a client without `data`/`resolve` support still receives eager edits);
- rev 34: `executeCommandProvider = { commands: [ "typednative.reanalyze" ] }`;
- rev 45: `workspace.fileOperations.willRename` filters `**/*.tn` files.

No other capability is advertised. `initialize` also records the project root from
`rootUri`, the first workspace folder, or `initializationOptions.input` (Section 5.1).

<a id="P56.4.3"></a>

The requests and notifications are:

```text
initialize, initialized, shutdown, exit
textDocument/didOpen, didChange, didSave, didClose
textDocument/hover
textDocument/definition
textDocument/references
textDocument/documentHighlight
textDocument/signatureHelp
textDocument/formatting
workspace/symbol
textDocument/rename
textDocument/prepareRename
textDocument/documentSymbol
textDocument/semanticTokens/full
textDocument/inlayHint
textDocument/completion
textDocument/codeAction
workspace/didChangeWatchedFiles
$/cancelRequest
```

A request outside this set is answered with the JSON-RPC `MethodNotFound` error by the protocol
layer. Sections 5.5.8, 5.20, 5.24, 5.25, 5.28 and 5.31 add their own requests (`textDocument/diagnostic`,
`workspace/diagnostic`, the call-hierarchy and type-hierarchy requests, selection ranges, document
links, folding ranges, code lenses, declaration/implementation/type definition and the file-operation
notifications). The server also implements the private methods `typednative/stdlibContent` (rev 33),
`typednative/explain` (rev 49) and `typednative/diagnosticsInRange` (rev 56), and routes
`window/workDoneProgress/cancel` through a custom
handler because the pinned protocol stack does not (rev 52); any other request is `MethodNotFound`.

<a id="P56.4.4"></a>

The analysis API used by the server is:

```text
Project::new(input, options)
Project::new_virtual(input, options) // rev 53: no manifest discovery
Project::analyze_frontend(overlay) -> Frontend
Frontend::analyze_semantics()      -> Semantic
Frontend::source_id(path)          -> SourceId?
Frontend::def_at(src, byte)        -> DefId?
Frontend::type_at(src, byte)       -> TyId?
Frontend::hover(src, byte)         -> Hover?
Frontend::declaration_span(def)    -> Span?
Frontend::references(def)          -> [UseSite]
Frontend::document_symbols(src)    -> [DocumentSymbol]      // rev 2
Frontend::workspace_symbols(query) -> [WorkspaceSymbol]     // rev 10
Frontend::semantic_tokens(src)     -> [SemanticToken]       // rev 2
Frontend::inlay_hints(src, range)  -> [InlayHint]           // rev 2
Frontend::completion(src, byte)    -> [CompletionCandidate] // rev 2
Frontend::signature_help(src, byte) -> SignatureHelp?      // rev 8
analysis::format_source(name, text) -> String?              // rev 9
Frontend::rename_plan(src, byte, new_name) -> RenamePlan | RenameRefusal        // rev 3
Frontend::code_actions(src, byte, code, primary_span) -> [CodeActionCandidate]  // rev 3
```

All queries are table-derived, except completion's context detection (the token before the cursor)
and the current-word range, which read the file text at the cursor. The rev 3 queries own the
rename/action planning in `crates/analysis` and return owned data (`RenamePlan`/`CodeActionCandidate`
with paths, spans and replacement text); they do not depend on LSP types. `tools/lsp` only validates
the category for the protocol error and maps the plan to `WorkspaceEdit`/`CodeAction`. No query
mutates the project. `Frontend::analyze_semantics` consumes the front-end value; the worker keeps the
queryable front-end until the semantic stage starts. The rev 7 reference and highlight queries add
no analysis API: the server composes `Frontend::def_at`, `Frontend::declaration_span` and
`Frontend::references` with the same span-to-path mapping the diagnostics use. Rev 8 adds
`Frontend::signature_help`, whose call/declaration planning lives in `crates/analysis` like
completion's and returns owned data. Rev 9 adds `analysis::format_source`, a free function over the
buffer text: formatting needs no front end and runs the compiler's formatter. Rev 10 adds
`Frontend::workspace_symbols`, a projection of `document_symbols` across the files of the
compilation.

<a id="P56.4.5"></a>

The server runs one worker thread that owns the `Project`, the current `Frontend` and the semantic
result. The async protocol layer owns only the transport, the overlay map, the generation counter and
the client handle. `symbol::Symbol` is `Rc<str>`, so no compiler value crosses the thread boundary:
the worker sends owned protocol data (spans, strings, numbers) only.

## 5. Algorithm

### 5.1 Project root selection

<a id="P56.5.1.1"></a>

The project input is selected once at initialization, in this order:

1. `initializationOptions.input`, when present. A relative path is resolved against the selected
   root directory.
2. A `rootUri` (or first workspace folder) that names a `.tn` file: that file is the input.
3. A root directory: `src/main.tn`, else `src/lib.tn`, else `main.tn`, else `lib.tn`.
4. A root directory with exactly one `.tn` file directly under it or under `src/`: that file.
5. Otherwise no project input is chosen; the first `didOpen` of a `.tn` file becomes the input. A
   `didOpen` of an `untitled:` buffer accepted by Section 5.33 becomes the input in the same way.

Initial input selection happens during `initialize`, but its analysis starts only after the
`initialized` notification and capability/progress setup. This prevents early diagnostics from
being suppressed before the protocol handshake finishes. A project already scheduled by a
client event is not restarted or switched back to its initial input.

<a id="P56.5.1.2"></a>

The input path is normalized to the compiler's absolute path form before it is passed to
`Project::new` (or `Project::new_virtual` for an untitled buffer, Section 5.33). A client that opens a
module of a package while the package input is known analyzes
the package input, not the module in isolation; the module is reached through discovery and the
overlay.

### 5.2 Document synchronization and overlay

<a id="P56.5.2.1"></a>

`didOpen` inserts the buffer text into the overlay and schedules an analysis. `didChange` applies
each content change to the current buffer in order (incremental synchronization: a range replaces
that UTF-16 range, a change with no range replaces the whole text) and schedules an analysis.
`didClose` removes the overlay and schedules an analysis from disk.

<a id="P56.5.2.2"></a>

`didSave` removes the overlay only when the saved text equals the buffered text; otherwise the
overlay stays, because the client's buffer is still the truth.

<a id="P56.5.2.3"></a>

Overlay paths are normalized with the same function the analysis uses, so a client URI, a relative
path and a compiler path name the same buffer. `package.tn.json`, `build.tn` and non-`.tn` files are
not overlaid in v1.

<a id="P56.5.2.4"></a>

`workspace/didChangeWatchedFiles` invalidates the current analysis and schedules a new one when an
event names a `.tn` source, `package.tn.json` or `build.tn`. An unrelated file (a note, an image, a
backup) is ignored, so a pull with the previous result id still answers `unchanged`. The VS Code
client's notifications for paths under the reserved `.tn-generated` output directory are ignored:
compiler output is not a new analysis input and must not retire its own virtual-source generation.
An ordinary source in a similarly named sibling directory remains eligible. The VS Code
client watches `**/*.tn`, `**/package.tn.json` and `**/build.tn`. Since rev 57 the invalidation is
per source: the server keeps each project's analyzed real source files and their content hashes, an
event whose bytes still hash to the analyzed text is a cache hit, an event for a changed analyzed
source reanalyzes only that file's project, a new or previously unread `.tn` file reanalyzes its
folder's project (or the default project when the path is that project's input), a `.tn` file with an
open buffer is skipped because the buffer is the truth, and a manifest event schedules every
registered project. The scheduled analysis is still a full analysis of the selected project, reusing
the parse/type caches and conditional body reuse of Sections5.35-5.36.

<a id="P56.5.2.5"></a>

A file outside the project, a non-`.tn` file and a closed buffer with no disk file are not analyzed
and produce empty query results. They are not protocol errors.

<a id="P56.5.2.6"></a>

An `untitled:` URI with the `typednative` language id is a virtual buffer (Section 5.33): `didOpen`
registers it, `didChange` applies to its overlay, `didSave` keeps it and `didClose` discards it and
publishes an empty diagnostic list for its URI. An untitled document with any other language id is
ignored.

### 5.3 Staged analysis and generation

<a id="P56.5.3.1"></a>

Every `didOpen`, `didChange`, `didSave`, `didClose` and watched-file event increments the generation
of the file's project (Section 5.22), stores that project's overlay snapshot with the generation and
asks its worker to analyze it.

<a id="P56.5.3.2"></a>

The project's worker runs `analyze_frontend` first. It publishes the syntax, resolution and type-check
diagnostics for that generation (Section 5.5), keeps the front-end for queries, and only then runs
`analyze_semantics`.

<a id="P56.5.3.3"></a>

The worker checks the current generation between the two stages and after the semantic stage. If a
newer generation exists, it abandons the semantic stage (or its result) and does not publish stale
diagnostics. Front-end diagnostics are never delayed by the semantic stage.

<a id="P56.5.3.4"></a>

Queries are answered from the most recent completed front-end whose generation equals the request's
generation. A query for an older generation returns `null`/empty rather than a result computed from
a newer buffer.

<a id="P56.5.3.5"></a>

The server publishes diagnostics for the files it reported in the previous generation and, for a file
that no longer has diagnostics, publishes an empty list for that file. It does not publish
diagnostics for files outside the compilation.

<a id="P56.5.3.6"></a>

The worker runs the analysis on the compiler's large stack (256 MiB, the same size the driver gives
its recursive passes). A source whose parsing, folding, type checking or lowering needs that depth is
analyzed normally instead of terminating the server with a stack overflow; the 33-level owned chain
of `tests/drop/deep_owned_chain.tn` (A16-03) is the case.

### 5.4 Position mapping

<a id="P56.5.4.1"></a>

LSP positions are **0-based lines** and **UTF-16 code-unit characters**. The compiler uses byte
offsets and one-based byte columns. The two conversions are exact:

- bytes -> position: `line_col` gives the one-based line and byte column; the UTF-16 character is the
  number of UTF-16 code units in the line prefix before that byte;
- position -> bytes: the line start plus the byte offset reached by scanning the line's UTF-16 code
  units for `character` units.

A surrogate pair is never split: a character position inside a pair maps to the byte offset of the
pair's first code unit. A line or character past the end is clamped to the line/file end. A `\r\n`
line break is not part of the line's text.

<a id="P56.5.4.2"></a>

A caret at a zero-width span is treated as inside the token when the client position equals the
span's start, and as outside when it equals a non-empty span's end.

### 5.5 Diagnostics

<a id="P56.5.5.1"></a>

Each compiler `Diagnostic` is published once, on the file of its primary label (the first label when
no label is primary). The LSP range is the label's span. The message is the compiler message, the
code is the compiler code, and the source is `typednative`.

<a id="P56.5.5.2"></a>

Severity mapping: `Error` -> `Error`, `Warning` -> `Warning`, `Note` -> `Information`,
`PerfNote` -> `Hint`. A child note with a source span becomes a `relatedInformation` entry whose
message is the compiler's text, `<level>[<code>]: <message>` (`note[N0000]: ...`, `performance
note[P1900]: ...`); a child note without a span is appended to the message as a new line in the same
form. The note's level and code are preserved, so the editor shows the same explanation the
command-line renderer does.

<a id="P56.5.5.3"></a>

An unlocated diagnostic (an invocation error with no source span) is published on the project input
at line 0, character 0, with its own code and message. A diagnostic whose label names a file outside
the compilation is not published.

<a id="P56.5.5.4"></a>

A panic caught by the analysis wrapper is published as the existing internal-compiler-error code
`E9000` on the input at 0:0, the server remains alive, and the next generation starts from fresh
state. The server does not invent a new diagnostic code for this or any other condition.

<a id="P56.5.5.5"></a>

The server also advertises `diagnosticProvider` (`identifier = "typednative"`,
`interFileDependencies = true`, `workspaceDiagnostics = true`) and answers `textDocument/diagnostic`
and `workspace/diagnostic` from the latest completed analysis (rev 20). The document report is
`full` with the same items the push published for that file and a `resultId` that is the project's
publication generation (rev 55); a request whose `previousResultId` equals that id is answered
`unchanged`. A request with another `identifier` is an empty `full` report. A workspace
report lists one `full` report per file of the analysis, or `unchanged` when the client's
`previousResultIds` carries the same generation. An unknown file yields an empty `full` report. Push
and pull carry the same set, so a client can use either; the push remains for clients that do not
pull.

<a id="P56.5.5.6"></a>

A W0302 diagnostic (a discarded `Result` expression statement) carries `DiagnosticTag.Unnecessary`,
so the client fades it as code with no effect. A W3202 diagnostic (a use of a declaration marked
`@deprecated`, Phase 32 rev 12) carries `DiagnosticTag.Deprecated`, so the client strikes the use
through and can show the marker's message from the diagnostic's note. The tags are independent: the
server builds the list from both flags (no current compiler code sets both), and a diagnostic with
neither has no tags. No other compiler diagnostic has a tag: there is still no unused-binding
diagnostic.

<a id="P56.5.5.7"></a>

When the compiler diagnostic code has a written explanation (the `diag::explain` table of Phase 00
rev 5), the published diagnostic carries
`codeDescription = { href: "typednative-doc:/diagnostics/<CODE>" }`. The server answers the custom
`typednative/explain` request `{ "code": "<CODE>" }` with the Markdown explanation, or `null` for a
code with no entry; a malformed request is `InvalidParams`. The VS Code client registers a
`typednative-doc` `TextDocumentContentProvider` and opens the virtual document as Markdown. A code
without an entry is published without `codeDescription`, so a link is never dead. The explanation is
the same text `tn explain <CODE>` prints, so the command line and the editor cannot disagree.

<a id="P56.5.5.8"></a>

A `workspace/diagnostic` request is a **full workspace scan** (rev 50), not only the files of the last
active analysis. The server walks every `.tn` file under each registered workspace folder (excluding
`node_modules`, `target`, `.git`, `.tn-generated` and `.vscode-test`, and not following symbolic
links; a visited-directory set prevents loops), analyzes each project's current input first, then
analyzes every remaining source as its own input. It uses the merged overlay of every project
(rev 54). It returns one `full` or `unchanged` report per
file under a workspace folder, plus the files those analyses report outside it. A clean file is a
`full` report with no items. The scan is cached for one scan generation and uses the current overlays
and analysis options; it does not change any project's published diagnostics.
`previousResultIds` is compared per file against the generation: a matching id is `unchanged`, every
other file is `full`. The scan runs one analysis per project input plus one per uncovered file, so it
is a pull-time operation, not a per-keystroke one.

<a id="P56.5.5.9"></a>

A document `full` report also coordinates the other files of the same project: when one of them has
diagnostics in the project's last publication, `relatedDocuments` maps its URI to a `full` report
with the same per-project `resultId` and those items. The map is omitted when no related file has
diagnostics, the requested file is never repeated in the map, and another workspace folder's files
are never attached. The document and its related files therefore invalidate together (one project
publication increments one result id); the range-limited request is Section 5.5.10.

<a id="P56.5.5.10"></a>

The custom request `typednative/diagnosticsInRange` takes
`{ textDocument: { uri }, range: { start, end } }` and returns `{ resultId, items }`. It reads the
published diagnostics of the document's project for that file (never re-runs the analysis) and keeps
those whose UTF-16 range intersects the requested range. Ranges are half-open (`[start, end)`); a
cursor range (`start == end`) selects the diagnostics that contain the cursor, and a cursor
diagnostic is selected by a containing query. `resultId` is the project's publication generation
(Section 5.5.9), so the answer is coherent with the document pull. An unknown or unopened file
returns an empty item list; a malformed range or one whose end precedes its start is
`InvalidParams`. The capability is advertised in
`experimental.typednative.diagnosticsInRange`; no standard method changes.

<a id="P56.5.5.7a"></a>

Rev81 requires an explicit code-specific explanation for every emitted compiler diagnostic code,
including constructor/helper forwarding, constant/branch-selected records and formatted performance
notes. Each entry describes the actual cause and useful corrective guidance, or identifies an
internal compiler defect where source repair is inappropriate. Shared codes explain their actual
emission families. Unknown or merely reserved codes have no fabricated/general fallback.
The same sorted explicit resource backs tn explain/--list, LSP codeDescription and virtual diagnostic
documents. New emitter/forwarder codes require a written entry and an audited inventory/test update;
a lexical source guard detects drift but does not replace review of new indirect emission families.

<a id="P56.5.5.11"></a>

Rev81 honours workspace.diagnostics.refreshSupport. A current diagnostic publication invalidates
foreground document-pull caches through the standard workspace/diagnostic/refresh request; correct
push or workspace-pull results alone cannot refresh a separately tracked foreground result.
Frontend-error generations are included even when no semantic publication follows. Coalesce pending
requests, ignore stale generations/removed owners and respect initialization. Client response waits
must not block the worker event pump. No refresh request is required for clients without support.
Verify actual editor error-to-clear transitions and imported-file changes, not only protocol arrays.

### 5.6 Hover

<a id="P56.5.6.1"></a>

`textDocument/hover` converts the request position to a byte offset and calls
`Frontend::hover`. The answer is `null` when no definition and no type is found.

<a id="P56.5.6.2"></a>

When an answer exists, the contents are Markdown: a fenced code block with the type name when the
type is known, then the declaration line when known, then the documentation block immediately above
the declaration. The type name uses the same nominal-aware text as signature help, completion and
inlay hints: a nominal type is named from the definition table and the common wrappers recurse. The
The documentation is the contiguous block immediately above the declaration: a run of `//` line
comments or a `/* ... */` block, with the comment markers (and the usual leading `*` of each block
line) removed. An attribute line directly above the declaration is skipped, and a blank line, a
`//@`/`//~` directive, an unterminated block or a code line ends the block. A position with no
resolved definition but with a nominal type documents that type's declaration (rev 33). The range is
the exact identifier span of the definition at the position, else the type expression's span, else
omitted.

<a id="P56.5.6.3"></a>

A position on a compiler-known member name (a field access or call name with no `Def`, or a
compiler-known member such as `Result.map_error` whose lowering also records a `Def`) answers with
the member's signature in the fenced code block and a short description. This covers the native value
members of Section 5.14.1 (`string`, `Slice`/`[T]`, `[T; N]`, `TypeSet`, `Ptr`/`NonNull`/`AlignedPtr`,
`Pinned`, `RawColumn`, `distinct`, a fieldless `@repr` enum, `Result.map_error`, `Atomic`, `Shared`)
and the type-level members (`T.typeid`, `T.size_of`, `T.align_of`, `T.type_name`, `T.typeinfo`,
`T.reflection`, `T.Size`, `T.Align`, the meta queries, and the type-level `distinct`/`underlying`) when
the receiver is a type. The range is the member identifier. A `Def`-backed member that is not
compiler-known keeps its declaration hover.

<a id="P56.5.6.4"></a>

A position on a declaration attribute's name answers with `attribute `@name(arguments)`` as the
declaration and a short description; the range is the attribute name.

<a id="P56.5.6.5"></a>

A definition whose `name_span` does not spell its name (a compiler builtin with a placeholder span)
reports no declaration line and no documentation. A parameter or local declaration reports its own
declared type from the type tables (`fn_param_defs`/`fn_sigs`, `local_types`), so a declaration and a
use of the same binding answer with the same type. When several definition spans contain the position
and have the same length, the innermost (later starting) definition wins.

<a id="P56.5.6.6"></a>

`type_at` indexes every expression node the checker typed, not only name uses and field accesses: a
literal, an operator, an index, a tuple element (`.0`), a vector component or swizzle, a range
`start`/`end`, and a call result on a chained receiver have a type. The innermost expression wins; a
name use with the same span keeps the same type. This is also the receiver type of Section 5.14's
member completion after `)`, `]`, a field or a swizzle.

<a id="P56.5.6.7"></a>

The shared type text names nominal types recursively inside function types, `Range`, `RangeFrom`,
`RangeTo`, `RangeFull`, `TypeSet`, `PackTuple`, `PackElement`, `Vector`, `Matrix`, `Simd` and `Mask`.
A prelude builtin answers from the builtin table: its signature is the type block and its description
is the documentation; the same signature is the completion detail. The placeholder-span guard of
P56.5.6.5 still suppresses a declaration line.

### 5.7 Definition

<a id="P56.5.7.1"></a>

`textDocument/definition` calls `Frontend::def_at` and then `declaration_span`. It returns one
`Location` for the declaration's name span (the exact identifier), or `null` when the position names
no definition or the definition has no source span.

<a id="P56.5.7.2"></a>

A position on a declaration's own name returns that declaration. A definition whose source is a
synthetic standard-library file (`<stdlib:...>`) returns a `typednative-stdlib:/<module>` URI
(Section 5.28.6), so the client opens the read-only embedded source; a generated namespace still
yields `null`.

### 5.8 Rename

<a id="P56.5.8.1"></a>

`textDocument/rename` is the only cross-file editing operation. The target is the innermost
declaration at the position. The editable categories are `Local`, `Param`, `Static` (a local
static), `GenericParam`, `Field`, `Struct`, `Enum`, `Class`, `Interface`, `Distinct`, `Variant`,
`Fn`, `Const`, `Global`, a `Method`, an `OverloadGroup` and its members, a module-local `type`
alias, and an import alias. `Field` covers a struct or class field; a structured variant's field
name is not a `Field` definition in v1, so renaming it is refused. A `Method` rename follows the
whole interface/virtual slot it fills (Section 5.8.3): the selected method, the same-name
contract/default methods of the interface and its super-interfaces, every type method that
implements one of those interfaces, every interface such a method fills, and every virtual/override
method in the selected class's vtable slot. A plain inherent, extension or associated method with no
such connection is an ordinary declaration. At the declaration of a required interface method the
method is the target, not the synthetic `Self` generic parameter that shares its name span. An
`Extension` block, `Predicate`, `BuildInput`, `BuiltinType`/`BuiltinFn`/`BuiltinVariant`,
the root module's `main`, any function declared `extern(C)`, `extern(native)` or `extern(public)`,
and a declaration whose name is part of an external ABI (`@repr(C)`, `@repr(public)`, `@symbol`, a
field of such a record or a variant of such an enum) are refused with `InvalidRequest` naming the
category. The server never falls back to a textual rename.

<a id="P56.5.8.2"></a>

The new name is validated before any edit: it must be a non-empty TypedNative identifier and must not
be a reserved word (Phase 01 Section 3.1), including the contextual words where they are reserved.
The request is refused with `InvalidRequest` otherwise. A name that is valid but causes a later
compilation error is applied; the next diagnostics report the error.

<a id="P56.5.8.3"></a>

The edit set is the declaration's exact `name_span`, every `UseSite` recorded for that `DefId` with
`exact = true`, and every import path segment that names the renamed declaration. A **struct
pattern** is parsed but has no checking or lowering in v1, so its type and field names are not
recorded and are not edited; a later increment that implements struct patterns must index them. The path segment
is the last span of `ImportBinding.path_spans` for a binding whose target is the declaration (a
single import, a group item or a re-export). An explicit alias and its `alias_span` are not edited by
a declaration rename: a use bound through an explicit alias has `UseSite.via_alias = true` (Phase 02
rev 9) and is left untouched. There is no textual search and no edit outside the recorded spans.

For a `Method` the edit set is the union of the declaration, the exact unaliased uses and the
import path segments of every method in its **slot component**. The component is the transitive
closure of: the selected method; the same-name methods of every interface the method belongs to (an
interface method) or fills (a type method), including the interface's super-interfaces; every type
method with that name whose type implements one of those interfaces (directly, through a base class
or through a sub-interface); every interface such a type method fills (one method can implement
several same-name interfaces); and the methods that fill the same class vtable slot (`virtual`,
`override` and the inheriting entries). A dynamic call through an interface value or a `T: I` bound
is an exact use of the contract/default declaration (the use index records it), so its call site is
edited; a call on a concrete receiver is an exact use of the selected concrete method. The component
is renamed all-or-nothing: if any declaration or use is outside the root package (a standard-library
or dependency interface slot, or a generated source) or part of an external ABI, the request is
refused (Section 5.8.5). When `initializationOptions.renameSplitSharedImplementers` is true and the
component contains unrelated same-name interfaces, the selected interface and its related hierarchy
(super- and sub-interfaces) are renamed as one side, and an implementer method that also fills an
interface outside that side is **duplicated**: the original keeps the old name for the other side and
the copy takes the new name for the selected side. The selected side's contract/default methods,
their dynamic uses and their non-shared implementers are renamed; the other interfaces and their
uses are untouched. Selecting the shared implementer itself is refused as ambiguous
(`Unsupported`), and a virtual or recursive shared implementer is refused. With the option off (the
default), the whole component is renamed together as before. An `OverloadGroup` rename edits the
group's
declaration and its exact uses (the calls). A member `Fn` rename additionally edits the member
identifier in every `overload` declaration whose resolved group contains the member's `DefId`: the
group membership is `Resolution::overload_groups` and the exact span is the AST's member span. The
checker records every explicit overload-group call that selected the member
(`CheckResult::overload_calls`) with the callee or method-name span
(`CheckResult::overload_call_spans`), and the use index records it as `UseKind::OverloadCall`. A
member rename replaces such a call with the new member name when the call is in the member's own
source file, where the member's name is in scope; a group call in another source is reference-only
(the group may be exported while the member is private, and the member name may not be imported).
A group call that selected another member is not a reference to this member and is never edited by
its rename. A `type` alias is not a `Def`: its declaration
`name_span` is read from the module's AST, and its uses are the `Resolution::type_alias_uses` entries
in the alias's own source whose preserved span spells the alias, because an alias is module-local
and a same-name alias in another module is a different alias.

<a id="P56.5.8.4"></a>

An import alias is renamed on its own: the target is the `ImportBinding` at the alias position, the
alias span is edited, and every use bound through that alias (`via_alias = true` and the recorded
use's source text equal to the old alias) is edited. The import path is unchanged, and uses of the
same declaration through another binding are untouched. A declaration reached through the alias is
not edited by the alias rename.

A **module alias** (`import lib as m;`) has no declaration target. Its rename edits the alias span
and every qualified use recorded in `Resolution::module_alias_uses`: the first segment of `m.Name`
in a type position or of `m.make()`/`m.Name` in an expression. A selectable position on the use
resolves to the same alias binding. A bare `import lib;` binding (no explicit alias) is not a rename
target, and a fully qualified path with no import is not a module-alias use.

<a id="P56.5.8.5"></a>

The declaration and every edit must be in the root package: a declaration in the standard library, a
dependency package or a generated source is refused with `InvalidRequest`, and so is a rename with
any use or import-path edit outside the root package. In a single-file build the root file is the
package. Every edit span must map to a real source file with a path; a span in a generated or
synthetic source refuses the whole request. `initializationOptions.renameOutsideRootPackage` (the VS
Code setting `typednative.rename.outsideRootPackage`) opts into editing a dependency package's real
source files: the root-package refusals are skipped, and the edit set may span the root and
dependency files. A synthetic/generated source (the embedded standard library) has no real file and
still refuses the whole request. Both `renameOutsideRootPackage` and
`renameSplitSharedImplementers` are read at `initialize` and by
`workspace/didChangeConfiguration`; the notification updates every worker/session and the already
analyzed front end, then schedules the next analysis, so a rename uses the new value without a
restart and the following generation keeps it.

<a id="P56.5.8.6"></a>

If any use recorded for the declaration has `exact = false`, the whole request is refused rather
than silently omitting that use. No allowed category has a non-exact use today: the coarse `Ok`/`Err`
constructor uses name builtins, which the category check refuses first, so this guard protects a
future category rather than a current spelling. The edit is all-or-nothing: one `WorkspaceEdit`
containing the declaration, all exact uses and the import path segments, grouped by file and sorted
by position, or an error. A rename to the same name returns the same edit set (a no-op edit); the server does not
invent a different result.

<a id="P56.5.8.7"></a>

`textDocument/prepareRename` is advertised (`prepareProvider` is true). At a position with a
renameable declaration or import alias it returns `RangeWithPlaceholder`: the exact identifier span
at the position (the declaration's `name_span` or the use's exact span) and its current source text
as the placeholder. A position that names no declaration or import alias returns `null`. A
recognized refusal (Sections 5.8.1, 5.8.3, 5.8.5 and 5.8.6: an unsupported category, a slot
component or edit outside the root package when the outside-root option is off, a shared implementer
selected under the split option, an `extern`/ABI name, the root `main`, a non-exact use or a
synthetic source) returns the same `InvalidRequest` message as `rename`; prepare has no new name and
does not validate one.
Prepare and `rename` share the target resolution, so prepare accepts exactly the positions rename
accepts and `rename` remains authoritative. The reported span is the identifier at the position; a
use bound through an explicit alias reports the alias spelling, while a declaration rename still
leaves that use untouched (Section 5.8.3). Cross-file edits are returned in
`WorkspaceEdit.changes`; the server does not open or save the other files.

### 5.9 Cancellation and stale results

<a id="P56.5.9.1"></a>

The server advertises `$/cancelRequest` support with the protocol layer's default cancellation. In
addition, a new generation makes every in-flight analysis and query result stale (Section 5.3).

<a id="P56.5.9.2"></a>

A cancelled request that has not produced a response is answered with the JSON-RPC
`RequestCancelled` error; a query that is dropped because its generation became stale returns
`null`/empty (Section 5.3.4), not an error. The protocol test cancels a hover request that is queued
behind a large analysis and requires `RequestCancelled` (rev 44).

<a id="P56.5.9.3"></a>

`window/workDoneProgress/cancel` with token `typednative/analysis` requests cancellation of only the
project/generation currently owning that progress token. Every analysis generation owns a fresh
cancellation token, bound to its worker thread while the compiler runs. Another project or generation
cannot reset or inherit the request. A superseding edit allocates a fresh token and invalidates old
query/publication keys; the last coherent frontend is retained for incomplete-buffer completion.
A cancelled parse is never inserted into the persistent parse cache.
The parser, resolver and checker poll the bound token at their top-level item loops; semantic stages
poll at their stage boundaries. Rev 81 adds sampled checkpoints in HIR/MIR lowering, recursive
walks, statement scans, fixed points and dependency/pair comparisons inside individual large items.
The active token is polled at most every 256 checkpoint visits; this is a work bound, not a
wall-clock deadline or preemption of a single allocation/library operation. A cancellation unwinds
with a private marker without invoking the panic hook. The existing worker catch/cancel path drops
partial products; query caches insert only after successful computation. Test-only deterministic
injection is opt-in and restores its token, budget and sampling counter on return or unwind. A cancelled generation publishes no diagnostics, discards its
front-end and semantic state, and ends its progress token with `analysis cancelled`; the previous
published diagnostics stay visible. A stale cancel after the owner ended or advanced is ignored.
Rev81 distinguishes the active invocation from newer queued work. Cancelling the still-running
progress owner may interrupt that invocation even when a newer generation is queued; it never
signals the newer generation's token. A finished owner cannot cancel its successor. Explicit project
shutdown cancels active/queued work, rejects new requests and closes queued replies without waiting
for other query-held worker references to drop. Ordinary edits still do not auto-cancel coherent
fallback analysis. No process-global cancellation flag is introduced.
Compiler callers without an explicit token use an independent thread-local context, uncancelled by
default. The driver never requests cancellation.

### 5.10 Failure handling

<a id="P56.5.10.1"></a>

Malformed params are `InvalidParams`. A valid request for an unknown file, a file outside the
project or a position with no token is not an error: it returns `null` (hover/definition) or an
empty edit set is avoided by refusing rename (Section 5.8). A request received before `initialize`
is `ServerNotInitialized`; a second `initialize` is `InvalidRequest` (the protocol layer's rules).

<a id="P56.5.10.2"></a>

An analysis panic is isolated (Section 5.5.4). A worker that cannot start or a missing project input
is reported as a `window/showMessage` error and the server answers empty results; it does not exit.

### 5.11 Document symbols

<a id="P56.5.11.1"></a>

`textDocument/documentSymbol` returns the declaration outline of the requested `.tn` file, built
from the AST (`FrontendData.flat_ast`, whose export wrappers are already flattened). Declarations
whose `span.src` is not the requested file are excluded. The outline is hierarchical:

- top level: `struct`, `class`, `interface`, `enum`, `distinct`, `function`, `const`, `let` global
  and `type` alias declarations;
- children: a struct/class's fields and methods; an interface's methods; an enum's variants; an
  `extension`/`implements` block's methods.

The **selection range** is the declared identifier's exact `name_span` (the `extension` keyword span
for an anonymous extension). The **range** is the declaration's span, which includes the body, so an
editor can fold the declaration. `SymbolKind` is the declaration's kind (Struct, Class, Interface,
Enum, EnumMember, Function, Method, Field, Constant, Variable, TypeParameter for a `distinct`/alias).
Imports, `build input`/`build generator`, test directives and nested local reports are not symbols.
No workspace symbols exist in F2.

<a id="P56.5.11.2"></a>

A file with syntax or resolution errors still yields the symbols the parser produced; a file outside
the compilation returns an empty list. The request carries no generation, so it is answered from the
current front end and becomes stale with the next generation like every other query.

### 5.12 Semantic tokens

<a id="P56.5.12.1"></a>

`textDocument/semanticTokens/full`, `.../range` and `.../full/delta` share one token list for the
requested file. The legend is fixed and shared by the server and the client:

```text
types: namespace, type, class, enum, interface, struct, typeParameter, parameter,
       variable, property, function, method, enumMember, keyword, comment, string,
       number, operator, decorator
modifiers: declaration, readonly, static, defaultLibrary, async
```

<a id="P56.5.12.2"></a>

Tokens come from these sources:

- the lexer: keywords, line/block comments, string/template text, numeric literals and punctuation
  operators (including the compound assignments `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `|=`, `^=`,
  `<<=`, `>>=` and `...`; the `<`/`>` delimiters of a type argument are punctuation operators, and
  the parser's `TypeSegment.args_span` splits a merged `>>` back into one operator token per closing
  delimiter, so a nested `Box<Box<i32>>` has four delimiter tokens, not a shift token);
- the compiler tables: every identifier whose exact span is a declaration (`Def::name_span`), a
  resolved use (`Resolution::uses` with `exact = true`), a field access
  (`CheckResult::field_accesses`), an import binding (`ImportBinding.local_name_span` or a segment of
  `ImportBinding.path_spans`), a type-alias use (`Resolution::type_alias_uses`), a module-alias use
  (`Resolution::module_alias_uses`) or a compiler-known member, classified by the target's `DefKind`:
  `Struct`/`Class`/`Interface`/`Enum`/`Distinct`/`BuiltinType` -> `struct`/`class`/`interface`/
  `enum`/`type`/`type`; `Fn`/`BuiltinFn` -> `function`; `Method` -> `method`; `Field` -> `property`;
  `Param` -> `parameter`; `Local`/`Static`/`Global`/`Const`/`BuildInput` -> `variable`; `Variant` ->
  `enumMember`; `GenericParam` -> `typeParameter`; a name preceded by `@` -> `decorator`.
  An import path segment before the imported declaration is `namespace`; the last segment of a named
  declaration import is the imported declaration's kind; an alias declaration is `namespace`.

A compiler-known member (no `Def`) is classified from the same tables hover and completion use: a
value receiver's native member is `method` or `property`; a type receiver's member is `property` (a
type property such as `T.Size`) or `function` with `static`; a `for field`/`for item` handle's
`Type` is `type` and its other members are `property` (or `method` for `has_attr`). A module alias
use and every module-alias path segment are `namespace`.

The modifiers are derived as follows: `declaration` on every `Def::name_span` and type-alias
declaration; `readonly` on an explicit `read` parameter, `let read`, `for read` and closure parameter
and on every use of that definition; `static` on a `DefKind::Static` declaration and on a type
receiver's associated function; `defaultLibrary` on a declaration or use whose definition lives in an
embedded standard-library source (`<stdlib:...>`); `async` on an `async function` declaration. The
modifier bitset uses the legend order above as bit 0..4.

An identifier with no recorded resolution is skipped, never guessed from spelling. A non-exact use
span is skipped because it may cover more than the identifier. A token that spans several lines is
split into one token per line. Tokens are emitted sorted and non-overlapping; a zero-length token is
omitted.

<a id="P56.5.12.3"></a>

All three requests are advertised: `range = true` and `full.delta = true`. The full request returns
the whole list with a `resultId`; `.../range` filters the list to the tokens that intersect the
requested UTF-16 range and carries no result id; `.../full/delta` recomputes the list and, when its
`previousResultId` matches the last answer for that document, returns one edit spanning the changed
slice (common prefix and suffix kept). An unknown or stale id is answered with full tokens, which the
protocol permits. The server never sends a partially correct delta. The full list is cached per
`(generation, path)` and invalidated when a new front end is analyzed; a range request filters that
cached list, so repeated requests at one generation do not re-lex (rev 42).

<a id="P56.5.12.4"></a>

When the lexer reports a keyword at a span the compiler resolved as a name (a contextual keyword used
as a field, method, binding or member), the resolved name's kind wins over `keyword`; a keyword with no
recorded name stays `keyword`.

### 5.13 Inlay hints

<a id="P56.5.13.1"></a>

`textDocument/inlayHint` returns these hints:

- the inferred type of each **unannotated** `let`/`const` binding in the requested range, as an
  inlay of kind `Type` with the label `": <type>"`, positioned at the end of the binding's name;
- the declared parameter name before each **explicit call argument** of a call whose declaration
  the checker selected, as an inlay of kind `Parameter` with the label `<name>: `, positioned at
  the argument's first byte (the same selection and receiver-offset rule signature help uses:
  `method_calls`, a UFCS tier-3 rewrite, the selected overload member, or the callee's
  definition); a parameter with no recorded name, an argument past the declared list and a
  receiver (never an explicit argument) contribute nothing, and an argument whose trimmed source
  text already spells the parameter name is skipped as self-documenting;
- the resolved type of a non-destructuring `for` element/index binding and of each `match`/`if let`/
  `while let` pattern binding, as an inlay of kind `Type` with the label `": <type>"`, positioned at
  the end of the binding's name;
- the inferred type of each **unannotated closure parameter**, from the closure expression's recorded
  function type, positioned at the end of the parameter's name;
- a descriptive label for a structural-loop binding: `": type handle"`, `": field handle"` or
  `": item handle"`, because the handle is a compile-time entity and has no single value type;
- the binding's explicit access mode appended to a type or handle label: `" [read]"`, `" [write]"` or
  `" [move]"`. An unmarked binding has no suffix; an unmarked `for` variable is a read access by the
  language rule but the hint shows only an explicit mark;
- the target type of an **implicit numeric widening** the checker recorded for an expression, as an
  inlay of kind `Type` with the label `"as <type> "`, positioned at the expression's first byte
  (`as i64 x`; `CheckResult::numeric_coercions` is the only source, so a same-type expression has no
  hint);
- the **common result type of a binary `+`, `-`, `*`, `/` or `%`** whose left or right operand was
  converted to the common numeric type, as an inlay of kind `Type` with the label `": <type>"`,
  positioned at the end of the expression. A comparison (`==`, `!=`, `<`, `<=`, `>`, `>=`) shows the
  operand widening but no result hint, because its result is `bool`.

A `let` binding with a declared type, a destructuring pattern, a `let local`/`let reduce` parallel
binding and a `let` with no initializer gets no type hint. A destructuring `for` pattern's bindings
are covered by the pattern rule; a binding inside a closure body or a block expression is reached
through the expression walk.

<a id="P56.5.13.2"></a>

Every type hint uses the checker's recorded type (`CheckResult::types`: at the `let`/`for`
statement node, at the pattern node for a pattern binding, or the closure expression's `TyKind::Func`
for a parameter) displayed with the shared nominal-aware type text (a nominal type is named from the
definition table, not by its kind). A numeric widening uses the conversion target recorded in
`CheckResult::numeric_coercions`, and a promoted operator result uses the type recorded at the
operator expression, with the same text. A binding whose type stayed unresolved, or a file with
front-end errors that left the type open, yields no hint for that binding rather than a guessed type.
The request's range is a UTF-16 range and filters hints by position (a widening by its first byte, an
operator result by its last byte); `resolve` is not advertised.

### 5.14 Completion

<a id="P56.5.14.1"></a>

`textDocument/completion` returns candidates in four contexts, decided from the file text at the
cursor and the AST that contains it:
1. **Member position** - the previous non-whitespace character is a single `.` that is not part of a
   numeric literal or a `..` range. The receiver is the innermost expression ending before the dot;
   its type is `Frontend::type_at` at the receiver's last byte, or, when the receiver is a type name
   (a `TypeRef`, or a `Path` resolving to a type), the type-receiver case below. An identifier that
   ends in digits (`i32.`) is not a numeric literal. The candidates are:
   - the receiver type's fields (`ty::type_field_infos`) for a struct or class, with
     `CompletionKind::Field` and the field's type as detail; and
   - the methods a call `<receiver>.<name>(...)` could select, with `CompletionKind::Method`:
     - a struct or class: its inherent and `implements` methods, the methods of its class base
       chain, the default methods of the interfaces it implements (when no same-named method is
       already offered), and extension methods declared on the type, a base class, or an interface
       it implements;
     - an interface value: the contract methods of the interface and its super-interfaces, and
       extension methods declared on those interfaces;
     - a type parameter: the contract methods of its interface bounds (the bound and its
       super-interfaces);
     - a primitive scalar: the methods of its `implements` blocks and its active extensions;
     - `string`: `clone`, `is_empty` and `len`; `Slice<T>` and `[T]`: `len`, `tail` and
       `get_unchecked`; `[T; N]`: `len` and `get_unchecked`;
     - `TypeSet<...>`: `len`, `contains`, `union`, `intersection`, `difference`, `is_subset_of` and
       `intersects`;
     - `Ptr<T>`, `NonNull<T>` and `AlignedPtr<T, N>`: `address`, `is_null` (not `Pinned`),
       `raw_read`, `raw_write` and `raw_offset`; `Pinned<T>`: `get`, `set` and `address`;
     - `RawColumn<T>`: `len`, `capacity`, `get`, `set`, `get_unchecked` and `push`;
     - a `distinct` value: `underlying`; a fieldless `@repr` enum value: `underlying`;
     - `Result<T, E>`: `map_error`;
     - `Atomic<T>`: `load`, `store`, `fetch_add`, `fetch_sub` and `compare_exchange`;
       `Shared<T, Policy>`: `read` and `write`.
   - **Type receiver** - when the receiver is a type name, the candidates are the type-level members
     and properties with `CompletionKind::Method`/`Property` (the reflection/layout methods `typeid`,
     `size_of`, `align_of`, `type_name`, `typeinfo` and `reflection`; the properties `Size`, `Align`,
     `Copyable`, `Movable`, `TriviallyRelocatable`, `FixedAddress`, `FixedAfterPin`, `NeedsDrop`,
     `ThreadTransferable`, `ThreadShareable` and `PointerFree`; the meta queries `field_count`,
     `field_name`, `field_type_name`, `generic_arg_count`, `interface_count`, `interface_name`,
     `attr_count`, `attr_name`, `attr_arg_count`, `attr_arg_name`, `attr_arg_value`, `type_guid`,
     `has_attr`, `attr_index_of`, `typeinfo_flags`, `is_movable`, `needs_drop`,
     `is_trivially_relocatable`, `is_copyable`, `is_thread_transferable`, `is_thread_shareable` and
     `is_pointer_free`; `variant_count`/`variant_index_of` for an enum; the type-level
     `distinct`/`underlying` for a `distinct`; `allocate` for a struct or class), the type's
     associated (receiver-less) functions with `CompletionKind::Function`, and an enum's variants with
     `CompletionKind::EnumMember` and the payload types as detail. Instance fields and methods are not
     offered for a type receiver.

   The native value and type-level members are the compiler-known surface
   (`crates/analysis/src/members.rs`); the checker's resolution remains authoritative at a call
   site, and the table is the editor projection of that surface.

   An extension method is offered only when its block is active at the completed source
   (`Resolution::active_extensions` or `Resolution::global_extensions`), exactly the call-site rule;
   an inactive pack contributes nothing. A method without the `self` receiver is an associated
   function reached through the type; it is not a value member but is offered in the type-receiver
   case. The detail of a method is `function(<name: type, ...>): <return>` with the receiver omitted
   and the declared types (a generic instance's arguments are not substituted); a method whose
   signature is not recorded has no detail.

   When the receiver has no value type, its name may still be a **module**: a module import
   (`import lib;`), a module alias (`import lib as L;`) or a root-level module path the compilation
   loaded (`lib`). The candidates are that module's exported declarations from the
   `ModuleGraph`/`ExportMap`, with the declaration's kind (a struct/class/interface/enum/type, a
   function or overload group, a constant or a variable). A named-declaration import
   (`import lib.Name;`) is not a module namespace and contributes nothing; a local value that
   shadows the module name wins because the value type is looked up first. The list is name-sorted
   with the normal completion rank. A multi-segment fully-qualified path (`a.b.`, `core.cmp.`) is
   parsed backwards: the first segment resolves through an import binding when it has one, and the
   remaining segments select a module in the graph or an on-demand module source. A receiver with
   neither a value type nor a module name yields no candidates.
2. **Identifier position** - locals, parameters and type parameters declared in the enclosing
   function/method before the cursor (shadowed names keep the nearest declaration), module-level
   declarations of this file (types, functions, constants, globals, type aliases), imported names of
   this file (`ImportBinding.local_name`) and the prelude names (`PRELUDE_TYPES` and
   `PRELUDE_BUILTIN_VALUES`). A name declared after the cursor in the same function is not offered.
3. **Line start** - when the text before the current word is whitespace only: the statement
   keywords inside a function body (`let`, `if`, `while`, `for`, `match`, `return`, `break`,
   `continue`, `try`, `region`, `parallel`, `concurrent`, `join`), or the item keywords at the top
   level (`function`, `struct`, `class`, `interface`, `enum`, `distinct`, `extension`, `implements`,
   `const`, `let`, `type`, `import`, `export`, `internal`, `when`, `for`, `build`).
4. **Attribute position** - the previous non-whitespace character is `@` and it starts a token (at the
   start of the file or line, or after whitespace, `;`, `{`, `}`, `(` or `,`): the candidates are the
   compiler-known declaration attributes (`abi`, `address_sensitive`, `align`, `extraction_target`,
   `fast_math`, `fixed_address`, `fixed_after_pin`, `global_allocator`, `must_handle`, `non_movable`,
   `opaque`, `reflect`, `repr`, `symbol`, `test`, `thread_bound`, `thread_follows`, `thread_safe`,
   `trusted_access`, `type_guid`) with `CompletionKind::Attribute` and the argument shape as detail.
   The replacement range is the identifier prefix after `@`. Attribute argument values are not
   completed, and an `@` inside an identifier is not an attribute position.

<a id="P56.5.14.2"></a>

Every candidate carries its `CompletionKind` (Variable, Parameter, Field, Function, Method, Property,
EnumMember, Attribute, Type, Struct, Class, Interface, Enum, Constant, TypeAlias, TypeParameter,
Keyword, Module), an optional detail (the nominal-aware type of a local/field, the declared signature
of a method or native member, the declaration kind of a prelude name, the argument shape of an
attribute) and the replacement range of the identifier prefix already typed. The list is deduplicated
by name with the nearest declaration winning and is sorted with locals/parameters first, then
fields/properties, then methods and other named declarations, then module names, then
keywords/attributes; inside one group the names are ordered alphabetically. Insert text is the name,
except: a snippet candidate carries `insertTextFormat = Snippet` and its template; an auto-import
candidate carries `additionalTextEdits` with the `import <module>.<name>;` insertion; and
`completionItem/resolve` is advertised (the candidate is already complete, so resolve returns it,
adding documentation from its data when present). The `Snippet` kind is part of the candidate set.
Module-member completion is the module case of Section 5.14.1, including loaded multi-segment
qualified paths. Rev81 delegates receiver applicability to a private checker projection using the
canonical extension receiver matching, type/const substitutions, bounds, receiver-dependent where
clauses and access requirements. Direct-import implements visibility and extension-pack activation
follow the same resolved module facts as calls. Enum values participate in nominal method lookup.
The editor must not suggest a write/move method through a read receiver.

Value and type-receiver method details substitute concrete receiver arguments, inherited class
arguments and implemented interface arguments. Method generics requiring future call arguments stay
declared/undecided; actual calls remain responsible for those constraints. Do not advertise an
associated const-generic form the checker explicitly rejects. Query inference mutates only a private
projection, never the completed compilation or its caches.

Resolved field/item descriptors and item sets offer their checked structural surface (field name,
index, Type and has_attr; item name, IsFunction, IsType and Type; set count). For descriptor Type
receivers instantiated by structural iterations, offer the intersection of members applicable to
all recorded types, including nested type/property receivers. Without a checked receiver record,
do not invent one from its spelling or choose an arbitrary structural iteration.

<a id="P56.5.14.3"></a>

While the buffer is being typed, a `receiver.` edit usually does not parse. For such a buffer the
server answers completion from the **most recent coherent front end** (for the receiver's type and
the recorded names) and reads the cursor context and the replacement range from the **current
buffer**; hover, definition, rename, symbols, semantic tokens and inlay hints answer empty until the
buffer parses again. This fallback applies to completion only.

<a id="P56.5.14.4"></a>

The native value members also include a vector's components and two-component swizzles (the checker
accepts the three/four-component forms; they are not listed), a tuple's elements (`0`, `1`, ...) and a
range's `start`/`end` (only the endpoint the form declares). The receiver type is P56.5.6.6's typed
expression, so completion works after `foo(x).`, `a[0].`, `(a + b).` and `v.xy.`.

<a id="P56.5.14.5"></a>

A prelude builtin's detail is its builtin-table signature, not the literal `prelude`; a name that is
both a prelude type and a callable builtin (`vec3`, `mat2`, `simd`) is offered once as the callable
form.

<a id="P56.5.14.6"></a>

**Import position.** When the text before the cursor is an `import` (optionally preceded by `export`
or `internal`) followed by a module-path prefix, the candidates are:
- every module path that starts with the prefix: the standard-library modules, the modules the
  compilation loaded and every `.tn` source under a package's `src`, with `CompletionKind::Module`
  and the whole path after `import` as the replacement range; and
- when the prefix contains a dot and the text before the last dot names a module, that module's
  exported declarations, filtered by the segment after the last dot. The replacement range is only
  that segment, so the candidate's label is the declaration name (`Array`) and selecting it completes
  `import alloc.array.Array`; the kind is the declaration's kind and the detail is `exported`.

A loaded module answers from `ModuleGraph`'s `ExportMap`. A module the compilation has not reached
(a standard-library module or an unimported package source) is parsed on demand: its `export`
declarations and `export import` re-exports are offered, while `internal` and module-local
declarations are not. Item-level `when`/`for type` bodies are scanned conservatively (all
contributed names are offered). `import c` is not an import position and yields nothing.

A **group import** (`import a.b.{X, Y as Z}`) uses the same export list: after `{` and after `,`
the module's exported names are offered, excluding the names already written in the group; after
`as` the imported name is suggested as the alias. The replacement range is the name segment of the
current entry. `import m as |` and `import m.X as |` suggest the last segment of the imported path as
the alias, and a typed alias prefix filters that suggestion.

**Auto-import.** At an identifier position with a non-empty prefix, a name exported by a module the
file has not imported is offered with `CompletionKind` of the declaration and
`additionalTextEdits = [import <module>.<name>;]`; loaded modules use the exact `ExportMap`, root
package sources are parsed on demand and the standard library is parsed once per process. A name
already visible in the file (including the prelude and imports) is not offered as an auto-import.
The insertion follows Section 5.15.2's placement (after the last import, else before the first item).

<a id="P56.5.14.7"></a>

**Other positions.**
- **Struct/class literal fields**: in a literal's name position (`S { | }`, `S { a: 1, | }`) the
  declared fields not yet written are offered with `CompletionKind::Field` and the field type as
  detail; a value position (`S { a: | }`) is not a field position.
- **Enum variants**: after a leading `.` (a contextual value, `is .`, `return .`) and in a `match`
  arm before `=>`, the variants of the scrutinee's enum are offered with
  `CompletionKind::EnumMember`; when the expected enum is not recoverable, the enums in the
  compilation are the fallback.
- **Type positions**: after `:`, `->`, an unclosed `<...>` and after `where`/`when`, only type-like
  candidates (structs, classes, interfaces, enums, distincts, type aliases, type parameters, prelude
  types and modules for a qualified path) are offered.
- **Attribute arguments**: `@repr(` offers `C`, `packed`, `column_major`, `row_major`, `public` and
  the integer representations; `@abi("family", |` offers the named `major` argument with insert text
  `major = `. Values already present are not repeated.
- **Snippets**: at the top level's line start, `main` and `test` offer function skeletons with
  `insertTextFormat = Snippet`. Inside a function body no top-level snippet is offered.
- **Contextual keywords**: the statement list adds `else`, `of`, `in`, `move`, `read` and `write`;
  the item list adds `where`, `move`, `read`, `write`, `async`, `virtual`, `override`, `trusted`,
  `extern`, `meta` and `static`. After `let`/`for` the binding modifiers `read`, `write` and `move`
  are offered; after `virtual`/`override`/`async`/`meta`/`trusted` the `function` keyword, and after
  `static` `let`/`function`. A modifier is only offered while the typed prefix still matches it.

### 5.15 Code actions

<a id="P56.5.15.1"></a>

The server advertises `codeActionProvider = { codeActionKinds: [ QuickFix ], resolveProvider: true }`.
`textDocument/codeAction` is answered from the server's own diagnostics for the requested file and
generation: the client's `context.diagnostics` is ignored (it may be stale or filtered). Only a
diagnostic whose primary span intersects the requested range contributes actions. An action is a set
of span edits; most fixes edit the diagnostic's file, and the E4305 visibility fix edits the private
declaration in its own file (Section 5.15.9, rev 47). The `analysis` query returns owned
`CodeActionCandidate { title, edits, preferred }` values whose edits carry a `Span` (and therefore a
source), for a compiler diagnostic and its primary span. The session groups the edits by real file
and the server returns one `WorkspaceEdit.changes` map keyed by the file URI; an action with no real
file is omitted, never partially applied. For a client whose capabilities set `codeAction.dataSupport`
and whose `resolveSupport.properties` contains `edit`, the server returns
`CodeAction { title, kind: QuickFix, diagnostics, isPreferred, data: { edit, preferred } }`
**without** the edit, and `codeAction/resolve` returns the same action with that whole
`WorkspaceEdit` as `edit`; `data` is preserved. Any other client gets the eager `edit` and no `data`,
so the fix still applies without a resolve round trip (rev 41).

<a id="P56.5.15.2"></a>

**Import a missing name (E0201).** The trigger is an E0201 diagnostic whose primary span is a
bare path naming `N` - the whole path expression, not the member segment of a qualified access
(`m.N` gives no import action). For each
module in the current module graph whose export map contains `N` and that belongs to the file's own
package or a declared dependency, excluding the file's own module and a generated C namespace, the
action inserts `import <module-path>.<N>;\n` after the last
top-level `import` or `import c` item of the file; when the file has no import item, it inserts
before the first top-level item, or appends at the end of a file with no items. The title is
`Import <module-path>.<N>`. There is one action per candidate module. No action is offered when the
file is in single-file mode (no module graph), when a binding with local name `N` already exists in
the file, or when the only defining module is the file's own module. A name that is only prelude
does not produce E0201.

<a id="P56.5.15.3"></a>

**Qualify with an imported module (E0201).** The trigger is the same bare-path E0201. For each `ImportBinding`
of the file whose target is a module (`import m;` or `import m as alias;`) and whose module's export
map contains `N`, the action replaces the primary span with `<local>.<N>`, where `<local>` is the
binding's local name. The title is `Qualify as <local>.<N>`. There is one action per candidate
binding; a named import of `N` does not count (the name would already resolve). A module binding of
the file's own module is not offered.

<a id="P56.5.15.4"></a>

**Add the `write` mark (W1101).** The trigger is a W1101 diagnostic whose primary span is the
argument expression. The action inserts `write ` at the start of the argument's span. The title is
`Add the `write` mark`; the action is preferred. No action is offered when the span already starts
with a `write` mark, when the argument is a `move` expression, or when the diagnostic is for a
receiver.

<a id="P56.5.15.5"></a>

**Remove the leading dot (E4614).** The trigger is an E4614 diagnostic. The action finds the
`PatKind::Enum` whose span contains the diagnostic's primary span and whose `dotted` is true, and
deletes its `dot_span` (Phase 01 rev 25). The title is `Remove the leading dot`; the action is
preferred. No action is offered when the pattern has no `dot_span`.

<a id="P56.5.15.6"></a>

**Discard a `Result` explicitly (W0302).** The trigger is a W0302 diagnostic whose primary span is
the ignored expression. The action inserts `let _ = ` at the start of the expression's span; the
existing `;` terminates the new statement. The title is `Discard the Result explicitly`; the action
is preferred. No action is offered when the expression is the trailing expression of its block:
wrapping it would change the block's value, so only a non-trailing expression statement is edited.

<a id="P56.5.15.7"></a>

**Replace an unknown attribute (W3201).** The trigger is a W3201 diagnostic. The action finds the
`Attribute` whose span contains the diagnostic's primary span and replaces its `name_span` with the
compiler's unique suggestion for the attribute path (the same suggestion the warning already
computes); the title is `Replace with @<candidate>`. Only the name is edited; the `@` and the
attribute arguments stay. No action is offered when the attribute or the unique suggestion is
unavailable. No diagnostic schema change is needed.

<a id="P56.5.15.8"></a>

When more than one action is available for one diagnostic (an E0201 with several import or qualify
candidates), each is returned and none is preferred. When exactly one action is available, it is
preferred for the single-fix codes (E4305, W1101, E4614, W0302, W3201) and for E0201. Identical
actions (same title and edit) are deduplicated. An action whose edit would be empty (the replacement
text equals the current text) is not returned. The actions are computed on the current generation; a
stale generation returns an empty list, and the next edit recomputes them.

<a id="P56.5.15.9"></a>

**Make a private declaration visible (E4305).** The trigger is an E4305 diagnostic carrying the
compiler's "defined here" note whose primary label is `not exported`; that label's span is the
declaration. The action finds the top-level `Struct`, `Enum`, `Fn`, `Class`, `Interface`, `Distinct`,
`Const` or `Global` whose span starts at the same offset and inserts one keyword: `internal ` when
the requesting source and the declaration belong to the same package of the package graph, `export `
otherwise. The insertion point is the declaration keyword, so attributes stay before it; for an
`extern(ABI)` declaration it is before the `extern` modifier, because the parser accepts `export
extern(C) function` and not `extern(C) export function`. The title is ``Make `<name>` `internal` ``
or ``Export `<name>` ``, and the single action is preferred. The edit is in the declaration's source,
not the diagnostic's. This private-declaration action does not handle the direct-import E4305
(the separate action below does), a declaration without an editable real source, an extension,
overload group or module-local type alias.

<a id="P56.5.15.10"></a>

**Import the defining module for a method (E4305, rev81).** A compiler-owned E4305 with a child
primary note labelled `add a direct `import` of this module` identifies the defining SourceId.
Resolve that source and the caller through the same checked ModuleGraph, then use its validated
logical ModulePath; do not parse a module path from diagnostic prose or method spelling.
Offer `Import <logical-module-path>` as one caller-file insertion using the existing import
insertion convention. An existing direct module import (including an alias), absent/unknown note or
module, same defining/calling module or missing action context yields no action. Preserve normal
range intersection, generation, no-op filtering, deduplication and preference rules.

The caller must be an editable real source of the root package, or a dependency caller explicitly
permitted by the existing outside-root opt-in. Synthetic/stdlib/.tn-generated callers are never
editable. The defining module must pass the existing real-source/package lookup and belong to the
caller package or a declared resolved dependency. A root caller can import a declared dependency
without editing it or enabling dependency mutation. Preserve the private-declaration visibility
fix above. This action neither exports declarations nor activates named packs; E4806 is separate.
Applying the supported action must eliminate that E4305 on reanalysis.

### 5.16 References and document highlights

<a id="P56.5.16.1"></a>

`textDocument/references` resolves the definition at the position with `Frontend::def_at` - the same
table-derived resolution hover and definition use - and returns every recorded use of that
definition. The declaration (`Def::name_span`) is included when
`ReferenceParams.context.includeDeclaration` is true and omitted otherwise. An **exact** use is
reported at its identifier span; a **coarse** use (`exact = false`, Phase 02 rev 9) is reported at
its enclosing node's span, and when the same node has both records the exact one wins, so one
occurrence is not listed twice. An overload-group call that selected the definition is reported at
its callee or method-name span (`UseKind::OverloadCall`), even though the source text spells the
group name; a group call that selected another member is not reported. An explicit import alias does
not split the reference set: a use
bound through an alias names the same definition and is reported (unlike rename, where the alias is
an independent local name, Section 5.8.3). The result is sorted by path and then by start position,
deduplicated, and includes reachable real, standard-library, synthetic and generated sources with
valid checked spans. Read-only sources use the project/generation-scoped virtual documents of
Section 5.28.7; their navigability does not permit edits under Section 5.8.5. A position with no resolved
definition, a file outside the compilation and a front end that did not reach a coherent state return
an empty list, not an error.

<a id="P56.5.16.2"></a>

`textDocument/documentHighlight` uses the same resolution and returns only the occurrences whose
span is in the requested file: the declaration (when its `name_span` is there and non-empty) and
every use in that file, exact or coarse at its enclosing span. The declaration is `Text`. A value,
field or storage use is `Write` when its node is the target of a plain or compound assignment and
`Read` otherwise; a method, type, variant, const or overload-group call use is `Text` (the index
records the declaration named, not an access mode for those categories). The assignment-target set is derived from the AST
(query-layer data; no compiler analysis changes), and the spans are sorted by byte offset and
deduplicated. An unknown file, a position with no definition and an incoherent front end return an
empty list.

<a id="P56.5.16.3"></a>

Both queries are generation-gated like every other query (Section 5.3.4) and are table-derived: no
textual search is performed and no new compiler state is built. They compose `Frontend::def_at`,
`Frontend::declaration_span`, `Frontend::reference_spans` and `Frontend::document_highlights` over
the `ty::uses::UseIndex` the front end already constructs.

### 5.17 Signature help

<a id="P56.5.17.1"></a>

`textDocument/signatureHelp` answers for the innermost call expression whose span contains the
position, and only when the position is strictly between the call's parentheses: a position on the
callee, on the opening parenthesis or after the closing parenthesis returns `null`, as does a file
with no coherent front end. The call's declaration is the one the checker selected:
`CheckResult::method_calls` for a method, the free function recorded by a UFCS tier-3
`Resolution::ufcs_rewrites` for a receiver-style call with no method, the selected
`CheckResult::call_targets` overload member, otherwise the definition the callee path resolves to
(`Resolution::def_of`).

<a id="P56.5.17.2"></a>

The signature is `function <name>(<parameter>, ...): <return>`. `<name>` is the selected
declaration's name. A parameter is `<access><name>: <type>`: the access qualifier is spelled only
for `write` and `move` (an unmarked or `read` parameter has no prefix), the name is the declared
identifier from `TypeTables::fn_param_defs`, and the type is the `fn_sigs` type rendered by
the analysis layer's shared nominal-aware text, which names a nominal
`struct`/`class`/`enum`/`interface`/`distinct` from the definition table and recurses through
optional, slice, owned-array, fixed-array, pointer, `NonNull`, `Pinned`, `AlignedPtr`, `RawColumn`,
tuple and `Result` wrappers; every other kind uses `TyCtx::display`. The selected signature
substitutes the call's generic arguments (rev 33): a method receiver's type arguments and the
call's own `call_substs` map each declared generic parameter to the argument type, so `id(1)`
renders `value: i32` rather than `value: T`; a non-selected overload candidate keeps its declared
types. The return is rendered the same way.

<a id="P56.5.17.3"></a>

A method's receiver is omitted from the parameter list: the receiver is parameter 0 whether it is
the callee's base (`value.m(args)`) or, for a UFCS rewrite and a qualified extension call, the first
argument; an associated function has no receiver. The active parameter is the number of explicit
arguments whose span ends before the position, clamped to the last declared parameter; a declaration
with no parameter reports no active parameter. The result lists the candidate signatures of the
overload group containing the selected declaration, in the group's declaration order; for a call that
is not an overload there is one signature. `activeSignature` is the selected member's index in that
list, and the selected label/parameter pair repeats the selected candidate for clients that read
only one. Each candidate carries its declaration's documentation block (P56.5.6.2) as
`documentation`; a builtin candidate carries the table's description (rev 33). A call whose callee
has a function type (`TyKind::Func`) and no declaration answers from that type: one candidate
`function <name>(<parameter>, ...): <return>`, with the declared access qualifiers, no parameter
names, and the active parameter from the explicit arguments. A call with no resolved declaration, no
usable `fn_sigs`/function-type signature, or a buffer that did not reach a coherent state returns
`null`; a candidate whose own `fn_sigs` entry is missing is skipped.

<a id="P56.5.17.4"></a>

A call whose selected definition is a prelude builtin in the builtin table (P56.5.6.7) answers that
table's signature instead of `null`: one candidate `function <name>(<parameters>): <return>`, the
active parameter from the explicit arguments (no receiver), and the same table entry's parameter
list. A builtin without a table entry keeps `null`.

### 5.18 Formatting

<a id="P56.5.18.1"></a>

`textDocument/formatting` formats the requested file's **buffer text** - the unsaved overlay when
the editor has one, otherwise the file on disk - and returns its canonical form as one `TextEdit`
replacing the whole document: the range starts at `(0, 0)` and ends at the position after the last
byte of the original text. The formatter is the compiler's own: `parser::parse` (the default
features, as `tn fmt` uses), the lexer's trivia as the comment table, and `pretty::format_crate`;
the analysis API is `analysis::format_source(name, text) -> String?`; the option-aware entry point
is `analysis::format_source_with_options(name, text, &FormatOptions)`, which returns the same text
with the editor's indentation unit and final-newline policy applied (rev 19). The
editor and `tn fmt`
therefore produce the same text, and every comment and `//@`/`//~` directive is preserved.

<a id="P56.5.18.2"></a>

When the canonical form equals the buffer text, the result is an empty list. A file the parser
rejects is not formatted: `format_source` returns `None` and the server returns an empty list (the
published diagnostics explain why). A file that is not part of the compilation, an unknown file and
a synthetic source also yield an empty list. The query is generation-gated like every other query;
the buffer text it reads is the one the current generation sent, so an unsaved edit is formatted.

<a id="P56.5.18.3"></a>

Both the full-document (`textDocument/formatting`) and range (`textDocument/rangeFormatting`)
requests are advertised (`documentFormattingProvider`/`documentRangeFormattingProvider`). The
full-document request returns one edit replacing the whole document. A range request formats the
whole buffer, computes a line-level diff against the buffer, and returns only the hunks whose
original span intersects the requested range; a hunk is returned whole, so a range can grow to the
lines the formatter changed. A range that contains no changed line yields an empty list. The line
diff is quadratic; when the original and formatted line counts multiply beyond 4,000,000 the server
keeps the common prefix and suffix and returns one coarse hunk for the changed middle, so a partial
range still gets a correct edit (Phase 56 rev 39).

`FormattingOptions` is applied without changing the canonical style: the default (`tabSize = 4`,
`insertSpaces = true`, one final newline) is byte-identical to `tn fmt`; `insertSpaces = false`
renders each whole 4-space indentation level as a tab, `tabSize` renders it as that many spaces,
`insertFinalNewline = false` drops the final newline, and `trimFinalNewlines` collapses extra
trailing newlines. `trimTrailingWhitespace` cannot reintroduce whitespace the formatter removed.
Leading alignment that is not a multiple of four (a block-comment continuation, a wrapped
expression) is left untouched.

### 5.19 Workspace symbols

<a id="P56.5.19.1"></a>

`workspace/symbol` answers across the files of every project (rev 54). It asks each project worker
for the ranked symbols of its compilation and concatenates the results in project-key order,
deduplicating by path, position and name. Each worker flattens
`Frontend::document_symbols` for every real source file - the AST-derived outline, so the symbol set
cannot disagree with the outline - and keeps the declarations whose name **fuzzy-matches**
`WorkspaceSymbolParams.query`: a case-insensitive match in which query characters may be skipped.
The match classes, best first, are an exact (case-insensitive) name, a prefix, a run or abbreviation
at a word boundary (the first character, after `_`, or at a camel-case hump), a substring, and a
gap-tolerant subsequence; a query character that is absent or out of order returns nothing. Matches
of the same class are ordered by fewer skipped characters, then a shorter name, then path and start
position. An empty query returns every declaration in path/position order. Each answer is a
`SymbolInformation`: the
declaration's name, its `SymbolKind` (the document-symbol kind), the exact identifier range as the
location, and the nearest enclosing declaration's name as `containerName` (a field or method of a
type or interface names that parent; a top-level declaration has no container).

<a id="P56.5.19.2"></a>

Only real source files are reported: a synthetic source (the standard library) and a generated
source are omitted. The virtual-source navigation extension in Section5.28.7 does not extend
workspace-symbol discovery or resolve. A file outside the compilation is not
part of the answer, because the query has no file parameter. No second symbol index is built: the
answer is exactly the outline projection, and a declaration the parser did not produce is not a
symbol. The server advertises `WorkspaceSymbolOptions { resolveProvider: true }`; a client without
`workspace.symbol.resolveSupport` receives flat `SymbolInformation` items that already carry their
range, so the old behavior remains for it.

<a id="P56.5.19.3"></a>

The query is answered from each project's current front end and becomes stale with the next
generation of that project like every other query; it has no document or position parameter.
Matching is the fuzzy/camel-case rule of Section 5.19 item 1 over the same outline projection - no
second index and no textual search - and an empty query is not an error.

<a id="P56.5.19.4"></a>

A client that declares `workspace.symbol.resolveSupport` receives nested
`lsp_types::WorkspaceSymbol` items. Each item's `location` is the file URI only (no range) and its
`data` is `{ "uri": <file or untitled URI>, "range": <the exact identifier range> }`.
`workspaceSymbol/resolve` takes such an item, parses `data.uri` and `data.range`, and returns the
same item with `location` set to a full `Location { uri, range }`. The request is stateless - it
reads only the client-preserved `data`, never the analysis - and a missing or malformed `data` (or a
non-URI string) returns the item unchanged. A flat client receives no `data` and never calls the
resolve request.

### 5.20 Call hierarchy

<a id="P56.5.20.1"></a>

`textDocument/prepareCallHierarchy` reports the function or method whose declared identifier
contains the position. A free function is kind `Function`, a class/struct/interface/extension/
`implements` member is kind `Method`; the item's `range` is the whole declaration and its
`selectionRange` the identifier. The `data` field carries the definition key the follow-up
requests echo. A position that does not name a function or method returns an empty list.

<a id="P56.5.20.2"></a>

`callHierarchy/incomingCalls` lists the functions/methods whose bodies contain a call the checker
selected as the target, with `fromRanges` the call-expression spans in that caller (several calls
to one target are one entry with several ranges). `callHierarchy/outgoingCalls` lists the targets
of the selected function's calls, with `fromRanges` the call-expression spans in the selected
function. The call target is the same selection signature help uses: a concrete method, a UFCS
rewrite, a selected overload member, the callee's function definition, or a dynamic interface/
bound/default call's contract/default declaration (the checker records that target as query data;
no language rule changes). A call to a builtin, a function value or a target with no declaration is
omitted because it has no hierarchy item. The entries are ordered by declaration position; a
recursive call is included.

<a id="P56.5.20.3"></a>

Both follow-up requests are generation-gated like every other query and answer empty for an
incoherent front end or an unknown definition key. Since rev 58 the index is built once per analysis
generation and reused by `prepare`, `incoming` and `outgoing`: the first query of a generation
builds it, a repeated query answers from it, and a new generation builds one new index. The index is
owned by the session (in memory) and is released by a cancel or an input/options change; no
persistent cross-generation call graph is written.

### 5.21 Packaging

<a id="P56.5.21.1"></a>

`npm run package` in `editors/vscode` compiles the client, copies the release
`typednative-lsp` into `server/<platform>-<arch>/`, runs `vsce package
--allow-missing-repository --skip-license`, and verifies the produced
`typednative-<platform>-<arch>-<version>.vsix` (a platform-specific package built with `vsce package --target`; rev 73). The copy is taken from `TYPEDNATIVE_LSP` when set, otherwise from
`tools/target/release/` (then `tools/target/debug/`). A missing binary fails the packaging step
rather than producing a package without a server.

The package carries the extension's runtime dependencies: the compiled client keeps
`require("vscode-languageclient/node")`, so the production `node_modules` entries
(`vscode-languageclient` and its transitive dependencies) are packaged and resolve from `out/`.
The verification step fails when the archive lacks the compiled client, that dependency or the
platform server.

<a id="P56.5.21.2"></a>

When `typednative.server.path` is the default `typednative-lsp`, the extension uses the bundled
binary for its own `process.platform`/`process.arch` if it exists, and otherwise falls back to the
configured name (`PATH`). A configured path always wins. A `.vsix` contains one platform's server;
a package for another platform is built there (or with `TYPEDNATIVE_LSP` pointing at a cross-built
binary). No binary or `.vsix` is committed.

### 5.22 Multi-root workspaces

<a id="P56.5.22.1"></a>

The server advertises `workspace.workspaceFolders.supported = true` and
`changeNotifications = true`. At `initialize` every `workspaceFolders` entry is registered with its
project input: the standard entry points (`src/main.tn`, `src/lib.tn`, `main.tn`, `lib.tn`), else
the single `.tn` file at the folder root or under `src`. Every folder with an input starts its own
analysis at `initialize` (rev 54): the server keeps one worker thread and one `Session` per project
key (a folder root, or the empty default project), each with its own overlay, generation, front end
and diagnostics. The folder named by `rootUri`, the first folder or the `input` option is the active
folder only for fallback routing and progress display; it does not suppress the other folders.

<a id="P56.5.22.2"></a>

Opening, editing or saving a file under a registered folder changes only that folder's session input
(to the opened file, or back to the folder entry point after a close) and schedules only that
folder's analysis. A publication replaces only that folder's files; the other folders keep their
published diagnostics. A query is routed by the file: the longest registered folder prefix, then
the active folder for a dependency/standalone path (its front end already loaded it), and the
default project for an untitled buffer. A query for a file of an inactive folder is answered from
that folder's last completed analysis, without opening it. `workspace/symbol` merges the ranked
symbols of every project (deduplicated by path, position and name). Type/call hierarchy items carry
opaque `data` containing the originating project, analysis generation and definition key. Follow-up
requests query only that existing project at that generation; unknown, malformed or stale data
returns an empty list. Generations are allocated monotonically across the server lifetime, so removing
and re-adding a folder never revives an old key. Every related item carries the same project and
generation context.

<a id="P56.5.22.3"></a>

`workspace/didChangeWorkspaceFolders` adds a folder with its input and starts its analysis, and
removes a folder by dropping its worker/session and clearing its diagnostics; when the active folder
is removed, the first remaining folder becomes active. `workspace/diagnostic` scans every folder
with the merged overlay of all projects, and a document pull reads the merged diagnostics. The
capability and notification are advertised even when the client sends one folder, so a single-root
client behaves as before. Analyses of different folders run concurrently (one worker thread each);
the work-done token is shared, so at most one project reports progress at a time, and the
cancel request targets only the project/generation owning that progress token.

### 5.23 Go to type definition

<a id="P56.5.23.1"></a>

`textDocument/typeDefinition` resolves the type of the innermost expression, field access or call
at the position (or, on a declaration, its declared type), looks through `T?`, `Slice<T>`, `[T]`,
`[T; N]`, `Ptr<T>`, `NonNull<T>`, `AlignedPtr<T, N>`, `Pinned<T>`, `RawColumn<T>`, tuples (first
element with a declaration) and `Result<T, E>` (`T` first), and returns the declaration span of the
first nominal type found. When the position names a struct, class, enum, interface, `distinct` or
generic parameter itself, that declaration is the answer. A primitive or structural type with no
declaration, an unknown file and an incoherent front end answer null.

### 5.24 Folding ranges

<a id="P56.5.24.1"></a>

`textDocument/foldingRange` answers from the buffer text alone (the unsaved overlay when present),
so it works while the front end is incoherent. A `{`, `(` or `[` whose matching closer is on a later
line than the line after it folds lines `open .. close - 1` (kind `region`; the closing line stays
visible). A run of two or more comment-only lines and a multi-line block comment (`/* ... */`,
nestable) fold as `comment`; a run of two or more lines starting with `import ` folds as `imports`.
Brackets inside string, template and character literals and comments are ignored, an unmatched
bracket folds nothing, and at most one range is reported per start line (the widest).

### 5.25 Code lenses

<a id="P56.5.25.1"></a>

`textDocument/codeLens` is computed from the lexer's token stream of the buffer (the overlay when
present), so it works while the front end is incoherent. A function preceded by `@test` gets a
"Run test" lens (`typednative.runTest`); a function named `main` at brace depth 0 gets a "Run" lens
(`typednative.runMain`). The range is the function name, the arguments are the absolute file path
and the function name, and `resolveProvider` is false. A `@test` ends at the next function, struct,
enum, class or interface.

### 5.26 Tasks (VS Code client)

<a id="P56.5.26.1"></a>

The extension contributes the task type `typednative` with `command` (`check`, `build`, `run`, `fmt`,
`test`, `lint`, `explain`), `file` (default `${file}`), `filter` (`test` only, passed as `--filter`),
`lint` (`lint` only, default `trusted`), `explain` (`memory`/`parallel`, mapped to
`tn check --explain-memory|--explain-parallel`) and `args`. The provider offers the commands for the
active file; `typednative.tn.path` (default `tn`) names the compiler. `build` is in the Build group and
`test` in the Test group; check/build/test/lint/explain attach the `$typednative-error` and
`$typednative-warning` problem matchers, which read the compiler's `path:line:col: level[CODE]: message`
line. The lens commands run `tn test <file> --filter <function>` and `tn run <file>` as such tasks.
Matching a test by substring is a known limit of `--filter`. The extension also contributes
top-level `main`/`function`/`struct`/`interface`/`extension`/`import` snippets, a JSON schema for
`package.tn.json` (the manifest keys and their validation), `semanticTokenScopes` for the fixed
legend, and a status-bar item showing the TypedNative error/warning counts.

### 5.27 Active file

<a id="P56.5.27.1"></a>

Opening, editing or saving a `.tn` file makes it the analysis input, so a module outside the entry
point's import graph receives its own missing-import diagnostics; closing the active file falls back
to the most recently opened file, then to the active workspace folder's project input. This section
records the rev 29 behavior whose revision note named it.

### 5.28 Navigation and virtual documents

<a id="P56.5.28.1"></a>

`textDocument/declaration` returns the single declaration site of the definition at the position,
using the same resolution and `Location` mapping as `textDocument/definition` (the language has one
declaration site per definition). A position that names no definition returns `null`.

<a id="P56.5.28.2"></a>

`textDocument/implementation` returns the declarations that implement the position's definition:
for an interface, every type whose `implements` clause names the interface or one of its
sub-interfaces, plus those sub-interfaces; for a class, every subclass; for a method, the connected
interface/virtual slot component used by rename (the same-name interface contracts/defaults and
their super-interfaces, the implementing type methods and the class vtable slot), excluding the
selected declaration itself. Any other definition returns an empty array. The answer is a list of
`Location`s sorted by source position.

<a id="P56.5.28.3"></a>

`typeHierarchyProvider` answers three requests. `textDocument/prepareTypeHierarchy` resolves the
nominal `struct`/`class`/`interface`/`enum`/`distinct` declaration at the position (a declaration or
a type expression) and returns one item: its name, its LSP kind, a short kind detail, the whole
declaration as `range`, the declared identifier as `selectionRange`, and the definition key as
`data`. `typeHierarchy/supertypes` returns the direct supertypes: a class's base and named
interfaces, an interface's super-interfaces, and the interfaces a struct/enum/distinct type names.
`typeHierarchy/subtypes` returns the direct subtypes: a class's immediate subclasses, an
interface's immediate sub-interfaces and the types that name it directly in an `implements` clause.
An item's `data` contains the project/generation-scoped definition key of Section 5.22.2; an
unknown, malformed or stale key returns an empty array. Because the pinned
`lsp-types` 0.94.1 has no static `typeHierarchyProvider` field, the server advertises its intent in
`experimental.typednative.typeHierarchyProvider` and registers `textDocument/prepareTypeHierarchy`
dynamically in `initialized` when the client supports dynamic registration, with a `typednative`
language document selector (including untitled and remote documents).

<a id="P56.5.28.4"></a>

`textDocument/selectionRange` answers one chain per requested position: the identifier or number
token at the position, then every AST node span (item, parameter/type, method, block, statement,
expression, pattern) that contains it, smallest first, and finally the whole file. Each range
contains the previous one. With no coherent front end the chain still contains the lexical token
and the file. A position outside every token starts at the smallest containing AST node.

<a id="P56.5.28.5"></a>

`textDocument/documentLink` returns, for the requested file only, a link for each `import c
"header.h"` (the range is the header text without the quotes) and each module import (the range is
the dotted path). A C header resolves against the importing file's directory, the analysis
`c_include_paths`, the package's `src`, the package root and every other package root; a missing
header keeps its range and tooltip with no target. A module import resolves through the loaded
`ModuleGraph`; an unloaded module resolves to a package `src`/root `.tn` file; a standard-library
module resolves to its virtual document (Section 5.28.6).

<a id="P56.5.28.6"></a>

The virtual standard-library document scheme is `typednative-stdlib:`. A declaration in
`<stdlib:core.cmp>` maps to `typednative-stdlib:/core.cmp`; the custom request
`typednative/stdlibContent` with `{ "uri": "typednative-stdlib:/core.cmp" }` returns the source text
of the module the compilation loaded, or of the embedded standard-library module when it was not
loaded, or `null` for another URI. The VS Code client registers a `TextDocumentContentProvider` for
the scheme that forwards to this request, and marks the opened document with the `typednative`
language. The virtual document is read-only: the server never analyzes it as an input and never
edits it.

<a id="P56.5.28.7"></a>

Rev 81 extends read-only navigation to every reachable synthetic/generated source with valid checked
spans. Standard-library compatibility URIs remain supported; other such sources have
`typednative-generated:` virtual documents. At the protocol boundary identities carry the owning
project/worker and analysis generation, and queries resolve explicitly in that owner. A stale or
removed owner cannot supply content or follow-up navigation; a URI never authorizes arbitrary file
reads. The content is the exact checked SourceMap text and ranges use that source's UTF-16 line map.

Definitions, declarations, references, implementation and call/type hierarchy preserve compiler
identity and the existing exact/coarse use policy. Dummy builtin spans do not become declarations.
Queries from an opened virtual reference document reuse its owning compilation and never create a
new analysis root. The client exposes read-only content providers, refreshes/invalidate them on
analysis changes, and rejects edits: rename, quick fixes, formatting and file operations must not
rewrite synthetic or generated sources even with outside-root rename enabled.

### 5.29 Editor settings and workspace commands

<a id="P56.5.29.1"></a>

The server advertises `executeCommandProvider` with one command, `typednative.reanalyze`; the request
increments the generation and re-runs both analysis stages over the active project. The VS Code
client exposes `TypedNative: Reanalyze Workspace`, which sends that request.

<a id="P56.5.29.2"></a>

The analysis switches `--strict-memory`, `--no-gc`, `--partial-moves`, `--deny-unknown-attrs`,
`--deny-trusted`, `--trusted-budget`, `--target-triple`, `--target-cpu` and `--target-feature` are
available three ways: the server command line (`typednative.server.args`), the
`initializationOptions` object (`strictMemory`, `noGc`, `partialMoves`, ... or an `analysis` member
with those keys) and `workspace/didChangeConfiguration`. The VS Code settings are
`typednative.analysis.*`; a configuration change applies to the next analysis (it increments the
generation) without a restart. A package's own `semantics` block still applies on top of these
defaults exactly as it does for the compiler.
An explicit empty `targetTriple` or `targetCpu` clears that override; a null `trustedBudget` removes
the limit. Missing or wrongly typed settings retain their previous value.

<a id="P56.5.29.3"></a>

A `textDocument/didChange` with a range edits the current buffer at that UTF-16 range; one without a
range replaces the whole buffer. The server declares `TextDocumentSyncKind.Incremental`. The overlay
semantics, generation bump and save/close rules of Section 5.2 are unchanged.

<a id="P56.5.29.4"></a>

`workspace/didChangeWatchedFiles` schedules a reanalysis of only the project whose analyzed source
actually changed (Phase 56 rev 57, P56.5.2.4): unchanged bytes are a cache hit, a changed analyzed
file reanalyzes its project, a manifest event reanalyzes every project, and an open buffer ignores
its disk event. A true per-file parse/type reuse remains the persistent-cache optimization
(Section 11). `workspace/diagnostic` is the full scan of P56.5.5.8, not the files of the last active
analysis.

### 5.30 Progress reporting

<a id="P56.5.30.1"></a>

When the client declares `window.workDoneProgress`, the server sends one
`window/workDoneProgress/create` request with the token `typednative/analysis` after `initialized`.
Each analysis reports two stages on that token: `$/progress` `begin` with message `front end`, then
`report` with message `semantic analysis`; the final diagnostic publication (the semantic stage or a
panic) sends `end`. A `window/workDoneProgress/cancel` with the same token cancels the running
generation: no diagnostics are published for it and the token ends with the message `analysis
cancelled` (Section 5.9.3). A stale stage or final event from an older generation is ignored and
never ends a newer generation's progress. A client without the capability receives no progress.
T56.8.100 is the case and W59 the step (rev 44); T56.8.109 and W67 record cancellation (rev 52).

### 5.31 File operations

<a id="P56.5.31.1"></a>

The server advertises `workspace.fileOperations.willRename` and `didRename` for file URIs and
registered remote filesystem providers (Section 5.31.2):
`**/*.tn` files and `**` folders. `workspace/willRenameFiles` handles each `.tn` old/new pair as a
module move: the moved file's module path is read from the module graph, the new path is its
source-root-relative `<dirs>/<stem>.tn` spelling, and every import whose longest module prefix names
the old module has that prefix span replaced by the new dotted path. A named declaration import keeps
its trailing declaration (`import render.camera.Camera` becomes `import render.optics.Camera`), an
alias keeps its alias, and one edit is produced per import path. Only real source files are edited;
the plan is empty when the old file is not a module of this compilation or when the new path leaves
the module root or is not a `.tn` file. There is no textual search and no edit to a fully-qualified
reference that has no import. A folder move expands over the compilation's module sources using
component-aware physical path prefixes; a similarly named sibling is not moved. A batch is
simultaneous and the longest matching old path wins for each source. Every coherent project's graph
contributes edits, grouped and deduplicated by source file (rev 81).

`workspace/didRenameFiles` remaps open buffers, overlays, folder roots, entry points and active inputs
without discarding unsaved text. It invalidates old source/token/diagnostic/query generations and
workspace scans and starts analysis of the new layout without requiring another text edit. Removed
URI diagnostics are cleared through the destination owner's worker event stream before its new
publications, so a full client socket cannot delay input remapping or reorder clears after newer
results. T56.8.102 is the original case
and W60 the original step (rev 45); T56.8.131 covers folder/batch operations and notifications.

<a id="P56.5.31.2"></a>

Remote operations within one registered provider (same URI scheme and authority, with the same
authorized provider tree) use its snapshot paths only as compiler locators. Apply the same
component-aware file/folder/root batch mapping to original client URIs, authoritative source and
directory snapshots, open buffers, inputs and roots in one coherent transition. Preserve unsaved
text, invalidate old query/content identities and diagnostics, and reanalyze without reopening
documents. Import edits retain each actual namespace binding and selected source root.

For a moved workspace root, subsequent workspace-folder and snapshot notifications must compose
with the rename rather than restore old mappings, lose live text or reject every new snapshot due
to a mismatched generation namespace. Cancel superseded scans/requests; stale old-root snapshots
cannot revive it. An intermediate removed root retains its open buffers until their new owner is
established. Cross-provider operations, sources outside registered roots, and read-only generated,
stdlib or explanation URIs do not authorize relocation or edits. Never materialize remote text or
fall through to host files. T56.8.132 covers this composition.

### 5.32 Test Explorer (VS Code client)

<a id="P56.5.32.1"></a>

The VS Code client registers `vscode.tests.createTestController("typednative", "TypedNative")` with a
default `Run` profile (`TestRunProfileKind.Run`). The controller is client-side; the language server
does not expose a test protocol, and no compiler diagnostic, language rule, code generation or link
step changes.

Discovery is lexical over every `**/*.tn` file of the workspace (excluding `node_modules`, `target`,
`.git` and `.vscode-test`): a `@test` attribute immediately before a free function declaration,
optionally with one `name = "<string>"` argument (an empty name is ignored, because `tn test`
rejects it) and an optional `trusted` modifier. Comments (`//` and `/* ... */`), string, template and
character literals are skipped, so text inside them never creates a test. Attribute groups are
expanded recursively in source order: `@group_attr(@test)` and a nested group can mark the
following function, and the existing custom name rules still apply. Other attributes and their
arguments do not create tests. The
item's label is the display name: the custom `name`, otherwise `<file-stem>::<function>` - exactly
the name the compiler's single-file runner uses. An item carries its file `uri`, the range of the
function identifier and the id `file:<uri>#<display>`; one file item groups the file's tests and is
omitted when the file has no test. An invalid placement (a nested function, a parameter, a result) is
discovered lexically and reported by `tn test` at run time, because the compiler is authoritative.

<a id="P56.5.32.2"></a>

A run selects the requested items (or every test when `include` is absent), expands a file item to
its tests, honours `exclude`, and executes one process per test:
`tn test <file> --filter <display> --exact`, with the `typednative.tn.path` executable (default `tn`)
and the file's workspace folder as cwd. Exit code 0 marks the test `passed`; any other exit marks it
`failed` with the captured stdout/stderr as the message and the test range as the location; a spawn
failure is `failed` with the spawn error. A `CancellationToken` kills the current child and marks the
remaining selected tests `skipped`. Output is appended to the `TypedNative Tests` channel and to the
run's output. Discovery refreshes at activation, on the Test Explorer refresh button
(`refreshHandler`), on document open/change/close (debounced by 300 ms; the open buffer text wins) and
on `.tn` file create/change/delete. The controller keeps no server state and sends no request.

<a id="P56.5.32.3"></a>

Rev 81 adds a versioned discovery index stored in VS Code workspace state. A cached entry is reused
only after reading current source text and matching its content hash, module name and index version.
Open unsaved text wins discovery but never replaces persisted disk-derived entries. Deletion, rename
and workspace membership changes invalidate obsolete entries; malformed persisted data is ignored.
An older asynchronous read must not recreate a deleted test or update a disposed controller.

The Run profile supports continuous runs. A saved source or filesystem change queues the selected
run; changes during an active run coalesce into one pending rerun. Each subscription serializes its
runs and honours the original include/exclude selection (an explicit empty include runs nothing).
Cancellation/disposal ends the subscription and prevents queued work. These are real `tn test`
executions; discovery alone never marks a test passed. Debug and measured execution coverage use
the retained executables and instrumentation specified in Section5.32.4.

<a id="P56.5.32.4"></a>

Rev81 adds real Debug and emitted-line Coverage test profiles. Debug reuses canonical selection,
rejects an unsaved selected source, builds a fresh retained artifact (Phase44 P44.25.8), validates its
manifest and launches an actual native engine with noBuild and canonical dispatch/environment.
A strict requireEngine path rejects absent engines instead of falling back to a process launcher.
Correlate session/tracker events by an opaque per-run identity, not globally active session. Run
selected tests serially; cancellation/disposal stops only its session and cleans all artifacts.
Pauses suspend test timeout policy. Only real exit/start-marker/abort-status/message evidence can
classify completion: build or session launch is never a passing result. Missing required engine
outcome evidence is errored/unclassified, never fabricated success. Verify original source stops in
parameterized tests and imported helpers through a native DAP session.

Coverage invokes Phase44 P44.25.9 and validates actual reports/build/source identity. Union eligible
lines/hits by original source and line when running one process per selected test; never sum duplicate
denominators. The profile is labelled executable-line coverage and supplies FileCoverage line totals
and detailed boolean StatementCoverage entries, with no branch/declaration count claims. A missing,
malformed or stale report supplies no coverage. Editing a covered source invalidates its decorations;
measurements never transfer to a later TestRun. Dispose data/artifacts with the run.

The stable coverage API requires VS Code>=1.88 and matching1.88.0 API types (official1.88 release/API
contract); do not cast around1.85 types or advertise coverage on an unsupported runtime. The extension
engine floor is ^1.88.0 and @types/vscode is pinned1.88.0 with a matching verified lockfile.

### 5.33 Untitled buffers

<a id="P56.5.33.1"></a>

A `didOpen` whose URI scheme is `untitled` and whose `languageId` is `typednative` is accepted
(rev 53). The server assigns it an absolute virtual path under the system temporary directory,
`.../typednative-untitled/<sanitized-stem>_<hash>.tn`, normalized to the compiler's path form. The
path is never created or written; it keys the overlay, the session input and the diagnostics, and it
is not observable by the client. Two URIs with the same display name have different hashes, and
reopening the same URI reuses its path. An untitled document with any other language id is ignored,
as is a request for a URI that was never opened.

<a id="P56.5.33.2"></a>

The input is analyzed as a virtual project (`Project::new_virtual`): a synthetic single-file package
rooted at the virtual path's directory, with no manifest discovery. A `package.tn.json` above the
virtual path is ignored, so an unsaved buffer does not inherit a real project's package semantics.
Imports are resolved from that synthetic root exactly as for any input; with no files under it,
normally only the standard library is available. The ordinary analysis pipeline (parse, resolution,
type check and semantic analyses) and every query are unchanged.

<a id="P56.5.33.3"></a>

`didChange` applies to the buffered text exactly as for a file (whole-document or ranged changes),
`didSave` keeps the buffer (there is no disk copy to re-read) and schedules the ordinary analysis,
and `didClose` discards the overlay and the path/URI mapping, publishes an empty diagnostic list for
the URI and makes the active input fall back to the most recent other open file or the active
folder's project. A request that arrives after the close answers `null`/empty; a request already in
flight when the buffer closes is dropped rather than answered with a temporary file URI.
Workspace pulls also return an empty full report for retired virtual document URIs so clients
with a separate workspace diagnostic cache can remove old errors. This does not analyze or scan
the closed buffer. Reopening that URI removes its retirement marker.

<a id="P56.5.33.4"></a>

Every location about the buffer carries the original `untitled:` URI rather than the virtual path:
push and pull diagnostics, definition/declaration/type definition/implementation, references, call
and type hierarchy items, document links, workspace symbols, code-action edits and rename edits.
Document symbols, folding ranges, code lenses, selection ranges, formatting, hover, completion,
signature help, inlay hints and semantic tokens describe the buffered text; the semantic-tokens
result id is keyed by the original URI. Rename follows the ordinary root-package rule, and the
synthetic graph's root is the virtual path's directory, so a declaration in the buffer is
renameable.

<a id="P56.5.33.5"></a>

An untitled buffer is independent of the registered workspace folders: opening one makes it the
active input without switching folders, and a `workspace/diagnostic` scan does not include it because
the scan walks the folders on disk. The virtual path is implementation-defined and is not part of
the contract.

<a id="P56.5.33.6"></a>

Rev 81 remote workspaces use one virtual source tree per explicitly registered non-file workspace
root. The client enumerates sources using its filesystem provider and sends a complete
`typednative/remoteWorkspace` snapshot `{ rootUri, generation, files: [{ uri, relativePath, text }] }`.
The server accepts only registered roots and strictly newer snapshot generations. Paths are relative,
component-safe, match their original URI below the root, and may not escape the virtual tree; invalid
or duplicate source entries reject the whole snapshot. No snapshot source is materialized on disk.

Open document text overrides the disk snapshot. Related files share one worker/project so imports
resolve between overlay-only sources through the compiler's namespace-root mapping, with exact-case
module names. All source locations map back to original client URIs, including unopened sources;
pull workspace diagnostics enumerate snapshot sources without requiring filesystem access on the
server. A new snapshot invalidates removed sources and scan/query generations. Closing a document
restores its snapshot text. Removing a workspace root stops its worker and drops its disk catalogue
and closed-source mappings; open dirty documents keep their text and move to a surviving owning
root, or to the existing standalone virtual-buffer mode. A client need not close/reopen the model
to make later edits queryable.
This source-only increment is extended by Section5.33.7, which specifies remote manifests,
locks and canonical dependency-graph resolution.

<a id="P56.5.33.7"></a>

Remote package-aware analysis has a distinct snapshot Project mode (`new_snapshot` /
`with_snapshot_caches`); untitled `new_virtual` retains its manifest-free synthetic semantics.
When a remote document opens before its folder registration arrives, registration relocates its
standalone backing identity, open text and analysis input into the provider tree before the first
snapshot. Queries keep the original URI and need no close/reopen cycle.
Registered roots of one URI provider/authority use related backing-directory paths so relative
package dependencies and nested ownership keep their ordinary meaning. Merge the relevant immutable
metadata/source snapshots, then open buffers with precedence, before analysis.

The snapshot may include `directories: [{uri,relativePath}]` to preserve existing empty source or
namespace directories. Validate directory URI/path identity and longest-root ownership just as for
sources; an empty relative path is permitted only for that exact registered root. Duplicate/conflicting
file/directory entries reject the whole update. The immutable reader preserves these directories and
invalidates graph/scan state on removal/re-addition. Clients without directory records retain
source-inferred directories. Enumeration uses FileSystemProvider.readDirectory, not a requirement
for a separate search provider, and does not follow symbolic directory links into cycles.

The canonical Phase43/44 package resolver, workspace discovery, hashes/lock verification and typed
build.tn parsing use an injected filesystem reader; the ordinary public disk APIs use the host
reader. Snapshot lookup is lexical and reads only supplied metadata/sources, never a missing path
from the host filesystem. Reuse existing graph algorithms/diagnostics and finalized namespace roots;
do not synthesize bindings from every package or silently substitute a successful synthetic graph.
Missing snapshot dependencies/invalid manifests/lock drift are canonical failures. Metadata changes
and removal invalidate graph/type/query/scan cache identities. No source file is materialized.

Module loads in snapshot mode use the same root mapping and exact-case rules over the overlay only
(embedded standard-library sources remain available). Reading/parsing a build graph does not execute
its actions or external tools. Unavailable generated/C-import inputs report explicit failures rather
than falling through to unrelated host files. Caller plumbing must select snapshot mode for remote
inputs/scans and preserve ordinary disk mode for local unsaved files; absence on disk alone does not
identify a remote source. Implementation evidence for this contract is tracked separately from the
source-only snapshot increment.

### 5.34 Launch configuration

<a id="P56.5.34.1"></a>

The VS Code client contributes the `typednative` debug type with the `launch` request only (no
`attach`). A configuration carries `program` (required, a `.tn` source), optional `executable`
(an explicit executable path that wins over the derived one), `args` (the program's arguments),
`cwd`, `env`, `noBuild` and `release`. VS Code expands its variables (for example `${file}` or
`${workspaceFolder}`) before the client receives the configuration; when `program` is absent the
provider fills the active editor's `.tn` file, and a program that is not a `.tn` source is a launch
error. The type is advertised by `contributes.debuggers` and activated by `onDebugResolve:typednative`;
the `TypedNative: Debug Program` command starts the same configuration for the active file.

<a id="P56.5.34.2"></a>

Unless `noBuild` is set, the client runs `tn build` through the configured `typednative.tn.path`, with
`-O2` when `release` is true. The working directory is the nearest ancestor (starting at the
program's directory) that contains `package.tn.json`, otherwise the program's directory; a
standalone build therefore publishes its executable beside the source. The build output is streamed
to the Debug Console as `stdout`/`stderr`. A non-zero build exit fails the launch with the captured
output and starts no program.

<a id="P56.5.34.3"></a>

The executable is the `executable` value when present; otherwise a package program uses
`<package>/target/debug/<stem><exe>` (`target/release/` when `release`), and a standalone program
uses `<program directory>/<stem><exe>`, where `<exe>` is `.exe` on Windows and empty elsewhere. The
child is spawned with `args`, the `cwd` value (default the package root, otherwise the program's
directory) and the process environment merged with `env`. Its stdout and stderr are streamed to the
Debug Console; its exit ends the session with the exit code. `disconnect` and `terminate` kill the
child and end the session.

<a id="P56.5.34.4"></a>

This is a launcher, not a source-level debugger. A `setBreakpoints` request is answered with
unverified breakpoints and never stops; stepping, variables, call stacks, threads, attach and a
full DAP debugger are out of scope (the phase's separate design). The configuration is entirely
client-side: it adds no LSP request, server state or compiler behaviour.

**Rev 72 (native engine).** The configuration provider builds the program first (a build failure
stops the session with the compiler's output), then chooses the engine: the path in
`typednative.debugger.path`, else `lldb-dap` on `PATH`, else the usual LLVM install directories. With an
engine the session is the engine's own (when no `lldb-dap` is found and the CodeLLDB extension
(`vadimcn.vscode-lldb`) is installed, the provider starts a CodeLLDB `lldb` session for the built
executable and ends its own): the extension returns a `DebugAdapterExecutable` for it and a
launch request carrying the executable, `args`, `cwd`, `env` and `stopOnEntry`; breakpoints,
stepping, stack frames, scopes and variables are the engine's answers over the debug information of
Phase 08, so the extension never fabricates a stop. The release debug configuration uses `-O2 -g`
under Phase08 rev15 and retains optimized debug information; stops and available variables may be
approximate, as documented in Phase08 rev20. With no engine the session is the rev 59 launcher: it runs the
built executable and answers every breakpoint as unverified, and a warning names the missing engine.

### 5.35 Persistent parse cache

<a id="P56.5.35.1"></a>

A session owns one parse cache and passes it to every analysis
(`Project::with_caches`, with a fresh cache for `Project::new`). The cache
key is the source name, the content hash of the effective text (the overlay when present, otherwise
the disk text) and the `partial_moves` parse switch. It stores the **pristine** parser output - the
AST and its parse diagnostics - before any post-parse rewrite, so every analysis receives a clone
and may mutate it freely. The cache is in memory only; nothing is written to disk.

<a id="P56.5.35.2"></a>

The cache owns the persistent `SourceMap` from which each analysis starts. `SourceMap::intern`
returns the existing `SourceId` when the name and text are unchanged, and keeps the same id while
replacing the text and line table when the file changed; a new file gets a fresh id. A cached AST's
spans therefore stay valid. The cache also keeps a node-id high-water mark: a later parse starts
above every cached node id, and a cached AST is cloned rather than reused by reference, so a
post-parse rewrite (the prelude extension, item-block expansion) never mutates the cached copy and
never duplicates synthetic items.

<a id="P56.5.35.3"></a>

An unchanged file is a cache hit and is not parsed again; a changed or new file is a miss and is
parsed starting at the high-water mark. The cache exposes `hits`, `misses`, `entries` and `sources`
counters. It is capped at 512 entries and evicts the oldest entry when full; the persistent source
table is retained so the surviving cached ids remain valid. Clearing the process or dropping the
session loses the cache.

<a id="P56.5.35.4"></a>

The map keeps sources that have left the compilation (a cached id may still need the text), so
`FrontendData::reachable_sources` lists the source ids of the current compilation. `workspace/symbol`,
`Frontend::source_id` and the LSP's watched-file source hashes consider only those ids; a removed
module is no longer a query source even though its text remains cached. The cache covers the parse
stage only: module discovery, resolution and the type check still run on a type-cache miss
(Section 5.36).

### 5.36 Persistent compilation type cache

<a id="P56.5.36.1"></a>

A session owns one type cache beside the parse cache and passes both to every analysis
(`Project::with_caches`/`with_virtual_caches`). The cache key is the normalized root path, the sorted
list of `(source name, content hash)` for every source of the current compilation, a hash of the
analysis options that affect checking (target triple/CPU/features, the semantic switches, the C-import
options and the other analysis fields; the query-time rename opt-ins are excluded) and a deterministic
hash of the package graph (package ids, metadata, roots, content digests and sorted dependencies). The
value is the coherent `FrontendData` plus its full diagnostic vector.

<a id="P56.5.36.2"></a>

The lookup happens after parsing, discovery and the layer/capability/target checks. A hit returns a
clone of the cached front end with the current parse-cache `SourceMap` and skips module resolution,
the prelude/extension-visibility/trusted checks and the whole-crate `ty::check_configured`; a miss
runs them and stores the new coherent result. The parse source map interns `<prelude>` so a cached
front end's prelude spans stay valid across analyses. A changed module, a changed option or a changed
package graph changes the key and misses; reverting can hit a retained older entry.

<a id="P56.5.36.3"></a>

`TypeCacheStats` exposes `hits`, `misses`, `entries` and `incremental`. The cache is in memory, keeps
four entries with oldest-entry eviction and is never written to disk. The unit of an **exact** entry
is the compilation, because the checker's tables are crate-wide; a body-only edit can reuse the
unchanged modules inside the checker (5.36.4-5.36.6). A cache hit still runs the semantic stage
(HIR/MIR and the analyses), so only the front-end type work is reused.

<a id="P56.5.36.4"></a>

A retained compilation is also a **per-module reuse candidate** when its root, analysis options,
source-name set and package **structure** (the graph without its source digest) match the current
one, its parse-cache identity matches, and every source whose content hash changed has the same
declaration fingerprint. The fingerprint hashes the module text with function and method bodies
blanked: a signature, field, variant, import or `const` edit changes it, and a body-only edit does
not. A `meta function` body and a free-function body that declares a nested item stay in the
fingerprint, because both can change declarations or compile-time values. The fingerprint is
computed after parsing and before resolution; the cached entry also stores the parse-cache identity
and the resolved definition sequence.

<a id="P56.5.36.5"></a>

After resolution the current definition sequence (the definition count and each definition's kind,
name, parent and index, locals and parameters included) must equal the cached one; otherwise the
candidate is discarded and the full check runs. The declaration phases then run as usual. The checker
requires its freshly built `TyCtx` to have the cached declaration-phase type count and an identical
kind prefix, then appends the cached suffix, so every cached `TyId` keeps its meaning. It adopts the
cached tables and per-node maps and the cached body/finish diagnostics of the unchanged sources, and
checks only the changed sources' top-level items. The synthetic `<prelude>` extension is always
checked again: it is parsed afresh at a new node-id start, so its new nodes need fresh types. `finish`
runs once for the merged result; deprecation and receiver-path diagnostics are re-derived from the
fresh resolution/tables, while pending bounds and the body-derived tail are retained for the unchanged
sources. `TypeCacheStats::incremental` counts a reused analysis.

<a id="P56.5.36.6"></a>

Limits: a body edit that adds, removes or reorders a local, parameter, `static let` or nested
declaration changes the crate-global definition sequence and falls back to the full check, as does any
declaration-text change. The reuse is in memory and requires the same parse cache (cached `NodeId`s
are only meaningful against the cache that minted them). The semantic stage still runs over the whole
crate. A diagnostic whose primary span is in an unchanged module but was produced by a changed
module's check is attributed by its primary source; a later generation could duplicate it (recorded,
not observed).

### 5.37 Build and run consume the analysis result (F0b)

<a id="P56.5.37.1"></a>

**Boundary (recorded 2026-11-25).** `--emit-build-graph` and `--emit-namespace-roots` print the
driver's own pre-stage: the evaluated `build.tn` graph, the C compile/archive/link actions (and, when
building, the nested `--shared` builds of a C host), the action graph and the namespace-root table.
That work is the driver's by D58 (the analysis crate must not depend on `build`, `link` or the
driver), and the analysis only re-evaluates the package graph. These two surfaces therefore stay in the
driver as intended surfaces, not as a migration backlog; moving them would mean splitting the driver's
`run_inner` pre-stage into a callable function, which is a separate refactor. `tn lint trusted` now runs through the analysis (rev 78); an unknown
lint name and the frozen C backend remain old-pipeline surfaces.

`tn build` and `tn run` run the ordinary source-only path's front end and semantic stages through
`analysis::Project`. The driver keeps build-action execution, codegen and linking. The build/run path
applies when the compilation is a plain LLVM build/run of a source input and no old-pipeline-only
surface is requested: no dump, `tn lint`, explain-memory/parallel option
(the token, resolution, AST, HIR, MIR, alias, loop, memory and parallel dumps excepted for `tn check`; revs 75-77), and not the frozen C backend. A file with native tests uses the build's text filter (none under
`--keep-native-tests`; rev 74). A `build.tn` target/action graph is allowed (the driver executes its
actions before the analysis), as are public ABI, `--shared`, `--emit-abi`/ABI-baseline compilations,
`--trusted-report` and command-line/C link inputs. Otherwise the old pipeline runs and the analysis
leaves the session untouched.

`--trusted-report` prints the resolved `trusted` listing from the analysis result before the build/run
continues to entry validation, codegen and linking. A front-end error suppresses the listing, matching
the old pipeline's early return; a semantic-stage error does not, because the old pipeline printed the
listing before HIR.

The ordinary `tn check` also runs through the analysis result, including `--emit-abi` and
`--trusted-report`: the report is the resolved `trusted` set and is printed after the front end
succeeds, so a semantic-stage failure does not suppress it. `tn lint context` runs the analysis front
end alone (the old pipeline stops after the type check) and reports the same W5101 diagnostics and
summary line. `tn lint trusted`, an unknown lint and `--trusted-report` with `build`/`run` keep the
old pipeline.

<a id="P56.5.37.2"></a>

The analysis receives the driver's persisted `build::GenerationState` through
`AnalysisOptions::generations`, so a generated namespace recorded by a previous build is visible to
this one and a newly generated namespace is recorded into the same state; `prune_generated` is true
for a build (a read-only command keeps `false`). `AnalysisOptions::text_filter` applies
`native_tests::strip_for_build` to the root and to every module the loader reads, preserving the
old pipeline's rule that a normal build does not check or emit `@test` bodies. `AnalysisOptions`
also carries the target facts and semantic switches exactly as `tn check` does.

<a id="P56.5.37.3"></a>

The driver's LLVM emission and link step is the shared `emit_llvm_and_link`; the entry signature
(`E5101`), the linker-symbol collection and the ABI manifest/baseline helper are shared, so the
analysis path and the old pipeline report the same diagnostics and produce the same cached artifact.
A public ABI declaration is compiled on this path (its surface checks are in `ty`); the checked
tables build the manifest, `--emit-abi` prints it and, in a build, writes `<output>.tnabi` beside the
executable, and an ABI baseline is compared (E5314/E5315/E5311) before codegen. `tn check --emit-abi`
prints the manifest from the same helper. The analysis supplies the header notes for a declared but
unlinked C library, so a link failure keeps the old note. A panic is the ordinary **E9000**; a
cancelled analysis ends without codegen. `tn check` and `tn lint context` share this front end;
`TN_F0B_TRACE` is a test-only marker for the check/lint and build paths. The build/run path answers
`--trusted-report` from the same result through `print_trusted`.

### 5.38 Thread-safe analysis state

<a id="P56.5.38.1"></a>

`symbol::Symbol` is `Arc<str>`: it stays content-compared, cheap to clone and behind the same alias,
and every `Symbol`-holding compiler type is `Send + Sync`. The shared parse and type caches are
`Arc<Mutex<T>>` (not `Rc<RefCell<T>>`); every access locks and a poisoned lock is recovered, so a
panic in one analysis does not make the cache unusable. `build::GenerationState` already uses
`Arc<Mutex<...>>` when shared with the build path.

<a id="P56.5.38.2"></a>

`Project` is `Send + Sync`. Two independent projects can run `analyze_frontend` and
`analyze_semantics` on separate threads, and two projects may share one parse cache and one type
cache (the cache keys keep their entries separate). The LSP keeps one worker thread per project;
per-folder parallel scheduling is not changed by this section, and the editor-facing behavior and
protocol are unchanged.

### 5.39 Non-local documents and remote editing

<a id="P56.5.39.1"></a>

A document URI with any scheme other than `file:` (`untitled:`, `vscode-remote:`, a virtual
filesystem) is a **non-local document**. `didOpen` with `languageId = "typednative"` registers it: the
server assigns an absolute virtual analysis path under `<temp>/typednative-virtual/`, ending in `.tn`,
with a URI hash so two same-named documents do not collide. The path is never created or written.
`file:` URIs keep their normalized local path. A non-TypedNative document is ignored.

<a id="P56.5.39.2"></a>

The virtual path is the analysis input and the overlay key, exactly as for an untitled buffer: the
project is synthetic, a manifest above the virtual path is ignored, and the client's text is the
only source. `didChange` (full or ranged) updates the overlay; `didSave` keeps it (there is no local
file to re-read); `didClose` clears the document's diagnostics, its overlay and both URI/path
mappings and restores the previous input. Every diagnostic, pull report, hover, definition,
reference, token, rename and code-action result maps back to the client URI through `path_uri`.

<a id="P56.5.39.3"></a>

`initialize` accepts a non-local `rootUri`/workspace folder without treating it as a local package
root. Registered remote roots use the client-provider enumeration and package snapshots specified
in Sections5.33.6-5.33.7; the server does not access their remote filesystem directly. Non-local
documents outside registered roots retain standalone virtual-project semantics.

## 6. Worked example

<a id="P56.6.1"></a>

Consider `main.tn` (the bytes are UTF-8; the `ÃƒÂ©` is two bytes in UTF-8 and one UTF-16 code unit):

```text
line 1: function main(): void {
line 2:     let value = 40;
line 3:     println(`ÃƒÂ© ${value}`);
line 4: }
```

- `value` on line 2 is declared at byte column 9 (0-based character 8); its use on line 3 is inside
  the template.
- Hover on the use returns the type `i32` and the declaration line `let value = 40;`.
- Definition on the use returns line 1 (0-based) or line 2 (1-based) at the declaration's name span.
- Rename to `answer` returns one `WorkspaceEdit` with two edits: the declaration on line 2 and the
  use on line 3. The `ÃƒÂ©` does not shift the character index because the editor counts UTF-16 units.
- References on the use returns two locations (the declaration and the use); `documentHighlight`
  marks the same two occurrences in `main.tn` with kind `Text`.
- A rename of `println` is refused: it is a prelude function, not a local.

## 7. Diagnostics

<a id="P56.7.1"></a>

The phase adds **no compiler diagnostic code**. Compiler codes pass through unchanged (Section 5.5);
the only new codes are JSON-RPC protocol errors, which are not compiler diagnostics.

| Condition | Result | Protocol code | Test |
|---|---|---|---|
| Malformed params | `InvalidParams` | -32602 | T56.8.10 |
| Request before `initialize` | `ServerNotInitialized` | -32002 | T56.8.9 |
| Rename of an unsupported category | `InvalidRequest` | -32600 | T56.8.6, T56.8.23 |
| Rename to an invalid or reserved name | `InvalidRequest` | -32600 | T56.8.7 |
| Rename outside the root package or with a non-exact use | `InvalidRequest` | -32600 | T56.8.23 |
| Cancelled request | `RequestCancelled` | -32800 | T56.8.9 |
| Compiler diagnostic | published unchanged | compiler code | T56.8.2 |
| Analysis panic | `E9000` on the input, server alive | E9000 | T56.8.8 |

<a id="P56.7.2"></a>

The mapping in Section 5.5 is a presentation rule, not a new compiler contract: the compiler's
severity, code, message and spans remain authoritative, and the command line and the editor report
the same diagnostic for the same program.

The rev 3 code actions reuse **E0201** (Phase 02), **W1101** (Phase 11), **E4614** (Phase 46),
**W0302** (Phase 03) and **W3201** (Phase 32). They add no diagnostic code and no severity change;
an action is offered only for the diagnostic it names, and applying it is an ordinary text edit whose
result the next analysis reports.

## 8. Test plan

<a id="P56.8.1"></a>

The v1 conformance cases are:

| ID | Case |
|---|---|
| T56.8.1 | Initialize advertises exactly the Section 5.4.2 capabilities and the UTF-16 encoding. |
| T56.8.2 | `didOpen`/`didChange` publish the front-end diagnostics, then the semantic diagnostics, for the current generation. |
| T56.8.3 | An overlay with the disk text and an overlay with different text produce the disk result and the buffer result respectively; `didClose` falls back to disk. |
| T56.8.4 | Hover returns the type and the declaration line; a position with no name returns `null`. |
| T56.8.5 | Definition returns the declaration's exact name span; a synthetic standard-library declaration returns the `typednative-stdlib:/<module>` URI. |
| T56.8.6 | Rename of a local/parameter edits the declaration and every use (F1); a field, a type, a function call and an import path rename in the root package, and a standard-library declaration or use is refused (T56.8.21-T56.8.23). |
| T56.8.7 | Rename validates the new name and refuses a reserved word; an unsupported exact span refuses the whole edit. |
| T56.8.8 | A forced analysis panic becomes `E9000`, the server stays alive, and the next generation succeeds. |
| T56.8.9 | A request before initialization is `ServerNotInitialized`; a newer generation makes an older analysis/query result stale; a cancellation is `RequestCancelled`. |
| T56.8.10 | Malformed params are `InvalidParams`; an unknown file is an empty result, not an error. |
| T56.8.11 | UTF-16 positions: a non-ASCII prefix and a CRLF file map to the same byte offsets in both directions. |
| T56.8.12 | A rename spanning the modules of the root package edits every file in one `WorkspaceEdit`; a use outside the root package refuses the whole edit. |
| T56.8.13 | Document symbols return the file's hierarchy with exact selection ranges; a discovered module returns its own items; an unknown file is empty. |
| T56.8.14 | Semantic tokens classify resolved declarations and uses, split a multi-line comment per line, skip unresolved identifiers and cover the legend's kinds. |
| T56.8.15 | Inlay hints show the inferred type of an unannotated `let`/`const` inside the requested range and omit annotated, destructured and parallel bindings; a `for` element/index binding and a `match`/`if let`/`while let` pattern binding show their type. |
| T56.8.16 | Completion offers locals/parameters in scope, module declarations, imports and prelude names; a name declared later in the function is absent. |
| T56.8.17 | Completion after `.` offers the receiver's fields and methods and refuses a receiver whose type is unknown: a struct/class offers inherent, `implements`, inherited and default-interface methods plus active extensions; an interface offers its contract methods and active interface extensions; a type-parameter bound offers its contract methods; a primitive offers its `implements`/active extension methods; `string`/`Slice`/fixed arrays offer their builtin methods; associated functions and inactive extensions are absent. |
| T56.8.18 | Completion at a line start offers the statement/item keywords and replaces the typed prefix. |
| T56.8.19 | The rev 2 capabilities (documentSymbol, semanticTokens full, inlayHint, completion with `.` trigger) are advertised and no other capability is added. |
| T56.8.20 | Phase 01 rev 25 spans: a struct/variant literal carries exact type/variant/field name spans, an enum pattern carries its variant and leading-dot spans, a contextual variant carries its name span, and an attribute carries its name span without `@` or arguments. |
| T56.8.21 | Rename edits a field (access, struct literal, inherited access), a type (declaration, literal, constructor, `is`, distinct), a variant (constructor, enum pattern, contextual), a function (its calls), a const, a global, a generic parameter and a local static, each with its exact declaration and uses. A routine used as a value is **E4924** unless it is `extern` (Phase 49 Section 2.6), and every `extern` name is refused, so the `Fn` category is exercised by its calls. |
| T56.8.22 | Rename crosses the modules of the root package and edits the import path segments; an explicit alias and its uses stay unchanged, and an alias can be renamed on its own. |
| T56.8.23 | Rename refuses an `extern` function, an `Extension`/`Predicate`/`BuildInput`/builtin, a slot component outside the root package, the root `main`, a stdlib/dependency/generated declaration or use, a non-exact use and an invalid/reserved name; the edit is all-or-nothing. |
| T56.8.24 | Import-missing-name: one candidate inserts after the last import; several candidates give one action each; no action for the current module, an existing binding or single-file mode; the insertion point is before the first item when no import exists. |
| T56.8.25 | Qualify: a module import and a module alias both offer `<local>.<N>`; a named import does not count; several module bindings give one action each. |
| T56.8.26 | W1101 inserts `write `, E4614 deletes `dot_span`, W0302 inserts `let _ = ` and W3201 replaces only `Attribute.name_span`; the no-op/unavailable guards (an already-marked or `move` argument, a receiver, a missing `dot_span`, a trailing block expression, a missing suggestion) are implemented but have no fixture because the checker does not emit those trigger forms. |
| T56.8.27 | Code actions are filtered by the requested range and the current generation; multiple candidates are not preferred, a single candidate is; identical actions are deduplicated. |
| T56.8.28 | `crates/analysis` unit tests cover `rename_plan` (categories, aliases, cross-module, refusals) and `code_actions` (the six single-file fixes, insertion points, ambiguity). |
| T56.8.29 | The rev 3 capabilities (`codeActionProvider` with QuickFix, rev 41 `resolveProvider`) and the rev 5 `renameProvider` with `prepareProvider` are advertised and the edits map to `WorkspaceEdit.changes`/`CodeAction`. |
| T56.8.30 | prepareRename returns the exact identifier span and its current text for a declaration and for a use, and `null` where no declaration or import alias is named. |
| T56.8.31 | prepareRename refuses the same categories as rename (a method, an `extern`/ABI name, the root `main`, an edit outside the root package, a non-exact use) with the same `InvalidRequest` message, and accepts exactly the positions rename accepts. |
| T56.8.32 | Method candidates carry `CompletionKind::Method`, the declared-signature detail with the receiver omitted, and the injected prefix range; they sort after fields, deduplicate by name, and an inactive extension is absent while a local one is offered. |
| T56.8.33 | References return the declaration and recorded exact/coarse uses across reachable sources, sorted and deduplicated, with exact records preferred for the same occurrence; `includeDeclaration = false` omits the declaration. Synthetic/generated targets use the read-only owner/generation-scoped documents of Section 5.28.7; invalid/dummy spans are omitted; a position with no definition returns an empty list. |
| T56.8.34 | Document highlights return the declaration and the exact uses in the requested file only, all with kind `Text`; a declaration in another file is not included, and a position with no definition returns an empty list. |
| T56.8.35 | Signature help returns the selected declaration's label and parameter labels for a free function, a method (receiver omitted), an associated function, a nested call (innermost), a generic declaration (its call substitution), a UFCS call (receiver omitted) and a selected overload member; `activeParameter` follows the argument under the cursor; a position outside the parentheses or on the callee returns `null`. |
| T56.8.36 | Formatting returns the compiler's canonical text as one whole-document edit, preserves comments and the `//@`/`//~` directives, and is idempotent; the unsaved overlay is formatted rather than the disk text, and a file the parser rejects yields no edit. |
| T56.8.37 | Workspace symbols return the declarations of every real source file whose name fuzzy-matches the query (exact, prefix, word-boundary run/abbreviation, substring or gap-tolerant subsequence, best class first), with the container name on a field or method; an empty query returns all in path/position order, a synthetic source is absent, and a missing name returns an empty list. |
| T56.8.38 | Rename edits a plain method across modules, a module-local `type` alias with its uses (not a same-name alias of another module) and an `overload` group with its calls; a member rename also edits the group's member-list identifier and direct calls. |
| T56.8.39 | Rename of a method that fills an interface/virtual slot edits the interface contract/default, every implementer and override in the connected component, and their uses (including a call through an interface value or a `T: I` bound); two same-name interfaces joined by one implementer rename together; a standard-library/dependency slot is refused because a component declaration is outside the root package. |
| T56.8.40 | Module-member completion after a module import or alias returns the module's exported declarations with their kinds and not its internal/private declarations; a named-declaration import is not a module namespace, a local value that shadows the module name wins, and the replacement range is the typed prefix after the dot. |
| T56.8.41 | Hover appends the contiguous `//` documentation block or `/* ... */` block above the declaration, stops at a blank line, a directive or an unterminated block, and names a nominal type with the shared text (`Point`, not `struct`); a type-only position documents the nominal type; completion details, inlay hints and signature help use the same text. |
| T56.8.42 | Signature help lists every member of the selected overload group in declaration order and sets `activeSignature` to the member the checker selected; a non-overload call has one signature. |
| T56.8.43 | References include a coarse use at its enclosing span and keep one location per node (the exact record wins); document highlights classify a value/field/storage assignment target as `Write`, a read as `Read`, the declaration or a method/type/variant/const as `Text`, and restrict the set to the requested file. |
| T56.8.44 | Inlay hints add a `Parameter` hint before each explicit argument of a checker-selected call (receiver excluded, self-naming argument skipped) and a `Type` hint for a non-destructuring `for` binding and each `match`/`if let`/`while let` pattern binding. |
| T56.8.45 | Workspace symbols rank an exact name before a prefix, a word-boundary run or camel/snake abbreviation, a substring and a gap-tolerant subsequence; ties prefer fewer skipped characters and a shorter name, the query is case-insensitive, and an absent or out-of-order character matches nothing. |
| T56.8.46 | With `renameOutsideRootPackage`, a rename edits a dependency package's declaration, its import path and the root uses in one `WorkspaceEdit`; without it the same rename is `OutsideRootPackage`, and a synthetic/generated source is still refused. |
| T56.8.47 | With `renameSplitSharedImplementers`, renaming interface A's contract leaves interface B and its calls unchanged and duplicates the shared implementer (the original keeps the old name for B, the copy takes the new name for A); the edited source re-checks cleanly, selecting the shared implementer itself is refused, and a virtual or recursive shared implementer is refused. |
| T56.8.48 | `documentRangeFormatting` is advertised and a range request returns only the line hunks that intersect the range (the whole-document request keeps its one edit); a range covering only a canonical line returns an empty list, and a file the parser rejects yields no edit in either mode. |
| T56.8.49 | `FormattingOptions` defaults are byte-identical to `tn fmt`; `insertSpaces = false` renders each indentation level as a tab, `tabSize = N` as N spaces, `insertFinalNewline = false` drops the final newline, and `trimTrailingWhitespace = false` cannot reintroduce trailing whitespace. |
| T56.8.50 | `textDocument/diagnostic` returns the pushed items in a `full` report with a result id, answers `unchanged` for the same `previousResultId`, and `workspace/diagnostic` reports the analysis files (the full workspace scan is T56.8.107); an unknown file is an empty `full` report. |
| T56.8.51 | prepareCallHierarchy yields the function/method item, incomingCalls lists each caller once with its call spans, outgoingCalls lists each callee once with the call spans in the selected function, a dynamic interface call is an incoming edge of the contract, and a position that names no function returns an empty list. |
| T56.8.52 | `npm run package` produces a `.vsix` containing `server/<platform>-<arch>/typednative-lsp`; a missing server fails packaging, and the extension uses the bundled binary only when `typednative.server.path` is the default. |
| T56.8.53 | A workspace with two folders analyzes the first; opening the second folder's entry switches the project (its symbols are answerable and the first folder's are not), and removing the active folder falls back to the first remaining folder. |
| T56.8.54 | The packaged `.vsix` resolves `vscode-languageclient/node` from its `out/` directory and contains the compiled client and the platform server; `scripts/verify-package.mjs` fails when any of the three is missing. |
| T56.8.55 | A value receiver offers the native members (string, Slice, array, TypeSet, pointers, Pinned, RawColumn, distinct, a fieldless `@repr` enum, `Result.map_error`, `Atomic`, `Shared`) and hover on one answers its signature and description. |
| T56.8.56 | A type receiver offers the type-level members/properties, its associated functions and an enum's variants; `Counter.` does not offer its instance fields/methods, `Shape.` offers `Circle`/`Square`, and `i32.` offers the type-level list instead of the global names. |
| T56.8.57 | After `@` the known attributes are offered with their argument shape, and hover on `@repr` answers the declaration and its description. |
| T56.8.58 | A prelude builtin with a placeholder span reports no user declaration line/documentation; a parameter and a local declaration report their own type and line. |
| T56.8.59 | Type definition of a struct value goes to the struct, of an optional binding goes to the payload type, and of a primitive is null. |
| T56.8.60 | Folding: a block folds up to the line before its closer, `else` branches fold separately, comment and import runs fold, a nested block comment folds once, text in literals is ignored and an unclosed bracket folds nothing without panicking. |
| T56.8.61 | Code lenses sit on the name of each `@test` function and of the top-level `main`, not on a method named `main`, and a broken buffer still answers. |
| T56.8.62 | The extension compiles, its manifest declares the `typednative` task definition, the lens commands and `typednative.tn.path`; running the tasks in VS Code is a manual check. |
| T56.8.63 | Hover answers for a literal, an operator, a tuple element, a vector swizzle, a range bound, an index and a call chain; completion after `v.`, `tuple.`, `range.`, `make(p).` and `words[0].` offers the expected members. |
| T56.8.64 | The shared type text names nominal types inside a closure, a function-type parameter, a `TypeSet` and a `Range` (`function(read Point) -> f32`, `TypeSet<..., Point>`), not `struct`/`class`. |
| T56.8.65 | A prelude builtin's hover and completion detail carry its signature and description (`size_of`, `vec3`, `print`). |
| T56.8.66 | A contextual keyword spelling that resolves to a field (`read`) is a semantic `property`, not `keyword`. |
| T56.8.67 | At `import ` the server offers the standard-library module paths and the root package's source modules; a typed prefix filters the full paths and the replacement replaces the whole path; hover on a path answers `module core.cmp` or `import alloc.array.Array` with its description. |
| T56.8.68 | Opening a `.tn` module outside the entry point's import graph makes it the analysis input, so an unimported `Array` is E0202 there; closing it falls back to the most recent open file, then the active folder's input. |
| T56.8.69 | A child note with a span is a `relatedInformation` entry with the compiler's `note[N0000]: ...`/`performance note[P1900]: ...` text; a spanless note is a new line of the message; the corpus sweep compares every fixture's severity, code, message and anchor with the compiler. |
| T56.8.70 | The 33-level `tests/drop/deep_owned_chain.tn` is analyzed by the worker (a symbol query answers) instead of overflowing its stack; the driver corpus parity sweep reports the same diagnostic headers for every fixture through `tn check` and the old compiler pipeline. |
| T56.8.71 | `import alloc.array.` offers `Array` (Struct), `import alloc.array.Arr` replaces only `Arr`, and `import alloc.array.Array` keeps the name; a loaded module, an unloaded standard-library module (`core.cmp`), a root-package module and the broken-buffer fallback all answer. |
| T56.8.72 | `import alloc.array.{` offers the module's exports, `import alloc.array.{ArrayIter, Arr` excludes `ArrayIter` and offers `Array` with the last-segment range, and `import alloc.array.{Array as ` suggests `Array` as the alias; `import alloc.array.Array as ` does the same. |
| T56.8.73 | An unresolved `Arr` offers `Array` (Struct) with `additionalTextEdits` containing `import alloc.array.Array;`; a loaded `core.cmp` offers `Equatable` with `import core.cmp.Equatable;`. |
| T56.8.74 | `S { \| }` offers the remaining fields (`x`, `y`) with their types, excludes a field already written, and a field value (`S { x: \| }`) is not a field-name position. |
| T56.8.75 | `is .`, `return .` and a `match (s) { \| }` arm offer the scrutinee enum's variants (`Circle`, `Square`) with `EnumMember`. |
| T56.8.76 | After `:`, `->`, `Box<` and `where`, only type-like candidates are offered; a local/value/function is absent. |
| T56.8.77 | `@repr(` offers `C`, `packed`, `public` and the integer representations; `@repr(pa` keeps `packed`; `@abi("pkg", \|` offers `major` with the insert text `major = `. |
| T56.8.78 | At the top level `ma` offers the `main` snippet (`Snippet` kind, `InsertTextFormat::Snippet`), a function-body line start offers none, and `completionItem/resolve` answers the candidate. |
| T56.8.79 | The completion provider triggers on `.`, `@` and `:`; the statement/item keyword lists contain `else`/`of`/`in`/`move`/`read`/`write`/`where`/`async`/`virtual`/`override`/`trusted`/`extern`/`meta`/`static`, and `let`/`for`/`virtual` offer their modifier contexts. |
| T56.8.80 | `core.cmp.` offers `Equatable`, `Comparable` and `Ordering` from a multi-segment module path, and an import alias prefix resolves the same way. |
| T56.8.89 | An explicit `let read` binding and its use show `[read]`, a `for read` element does, a `for type`/`for field` binding shows `type handle`/`field handle`, an unannotated closure parameter shows its inferred type, and the extension verifies the schema/snippets in the `.vsix`. |
| T56.8.90 | The semantic legend advertises the five modifiers; a full answer carries a `resultId`, the range request omits tokens outside the range, and a delta after an edit returns a non-empty edit (or full tokens for an unknown id); import segments, type-alias uses, `s.len()`, `i32.Size`, `f.name` and `+=` are classified. |
| T56.8.91 | `import lib as m;` renamed from the alias or from `m.Name` edits the alias and every qualified use, and a declaration rename leaves the alias untouched. |
| T56.8.92 | `references` on a standard-library type includes a `typednative-stdlib:/alloc.array` location. |
| T56.8.93 | `initializationOptions.analysis.noGc` reports E2004 for a class, `didChangeConfiguration` with `noGc: false` removes it without a restart, a ranged `didChange` replaces only the edited range, and the command-line parser accepts the analysis switches and refuses an unknown argument. |
| T56.8.94 | A discarded `Result` expression statement publishes W0302 with `DiagnosticTag.Unnecessary` (tags `[1]`); another warning carries no tag. |
| T56.8.95 | A 2500-line original and formatted buffer (a 6,250,000 line-count product) diff to one middle hunk between the common prefix and suffix; identical buffers yield no hunk. |
| T56.8.96 | A `didChangeWatchedFiles` event for `notes.txt` does not invalidate the analysis; one for another `.tn` source schedules a reanalysis and the next pull answers `full`. |
| T56.8.97 | With `codeAction.dataSupport` and `resolveSupport.properties = [edit]`, an action carries `data` and no `edit`, and `codeAction/resolve` returns the edit (`write ` for W1101) with `isPreferred`; without those capabilities the action carries the eager edit. |
| T56.8.98 | Two full semantic-token requests at one generation return the same list and the second is a cache hit; a new generation (edited overlay) misses and returns the new tokens; a range request filters the cached list and is a hit. |
| T56.8.99 | In `Box<Box<i32>>` the outer `<`, inner `<` and both `>` are one-byte operator tokens; the merged `>>` is split into two closing delimiters and no two-byte `>>` token remains. |
| T56.8.100 | With `window.workDoneProgress`, the server creates `typednative/analysis` after `initialized`, then a `didOpen` reports `begin` (front end), `report` (semantic analysis) and `end` on that token. |
| T56.8.101 | A hover request queued behind a large analysis and then cancelled with `$/cancelRequest` receives the JSON-RPC `RequestCancelled` error (`-32800`). |
| T56.8.102 | Moving `render/camera.tn` to `render/optics.tn` returns edits for `import render.camera;` and `import render.camera.Camera;` replacing `render.camera` with `render.optics`; the capability advertises `**/*.tn`. |
| T56.8.103 | `let wide: i64 = narrow` with `narrow: i16` shows `as i64 ` before `narrow`; `narrow + other` with `other: i64` shows the operand widening and `: i64` at the expression end; `id(narrow) + other` widens the generic call; an `i32 + i32` and a comparison produce no result hint. |
| T56.8.104 | An E4305 on `import lib.Thing;` in the same package offers `internal ` for `Thing`, edits only `lib.tn` (`internal ` before `struct`) and re-analysis is clean; a dependency package's private `Hidden` offers `export `; a client that defers the edit gets it back from `codeAction/resolve` with the declaration file's URI. |
| T56.8.105 | The extension's `discoverNativeTests` finds the default `sample::adds` and the custom `adds two` in source order, ignores `@test` inside comments, strings and a non-test attribute, accepts `trusted` and comments between tokens, and returns the function identifier's position; `nativeTestArgs` returns `test --filter <display> --exact <file>`; `npm test` is green. A manual probe runs `demo::adds` and `named test` with exit 0 and `demo::fails` with exit 1. |
| T56.8.106 | An E0301 diagnostic publishes `codeDescription.href = typednative-doc:/diagnostics/E0301`; `typednative/explain` for E0301 returns the Markdown reference, an unknown code returns `null` and a missing `code` is `InvalidParams`; a code without an entry has no `codeDescription`; `tn explain E0301` prints the same reference and `tn explain --list` lists it. |
| T56.8.107 | With `main.tn`, an unimported `extra.tn` (E0301) and a clean `clean.tn` in a workspace folder, `workspace/diagnostic` returns three full reports, `extra` carries E0301 and `clean` no items; a second request carrying every result id answers `unchanged` for all three. |
| T56.8.108 | A member rename edits the declaration, the group member list, the direct call and the group call that selected it (`pick(1)` -> `initial(1)`), but not `pick(n)` that selected another member; `references` on the member lists `pick(1)` and the direct call; in a cross-module caller the group call is a reference but stays `pick(1)`. |
| T56.8.109 | A `window/workDoneProgress/cancel` with `typednative/analysis` sent while the front end is paused (the stdio test sets `TN_LSP_TEST_ANALYSIS_PAUSE_MS`) ends the token with `analysis cancelled` and publishes no `publishDiagnostics`; the next `didChange` publishes `E0301`, so the server survived. A direct `Project::analyze_frontend` with the flag set returns no diagnostics and no front-end data; the reset flag analyzes normally. |
| T56.8.110 | A `didOpen` for `untitled:Untitled-1` with the TypedNative language id publishes its type error under that URI; pull diagnostics, hover, definition, semantic tokens and rename answer from the overlay (the rename edit's key is the original URI); `didClose` publishes an empty diagnostic list for the URI and a later hover is `null`. A `Project::new_virtual` buffer inside a package with `no_gc` does not inherit E2004, while `Project::new` on the same path does. |
| T56.8.111 | Two workspace folders with one type error each publish both diagnostics without either file being opened; `workspace/symbol` for Alpha and Beta returns both, a hover in the never-opened Beta answers from its own session, `workspace/diagnostic` scans both and applies the edited folder's overlay, removing Beta drops its symbols and adding it back starts the analysis again. |
| T56.8.112 | A clean entry point that imports a file with E0301 gets a `full` document report whose `relatedDocuments` contains the imported file with the same result id and E0301; the stable result id answers `unchanged`; `identifier: "another-provider"` is an empty `full` report with no related documents. |
| T56.8.113 | A file with E0301 on lines 0 and 2: `typednative/diagnosticsInRange` over line 0 returns one item at line 0, over the whole file returns two, over the clean middle line returns none, an unknown file returns no items, and a reversed range is `InvalidParams`; the capability is advertised in `experimental.typednative.diagnosticsInRange`. |
| T56.8.114 | Two folders, each with `src/main.tn` importing `src/lib.tn` and an E0301 in its own `lib.tn`: after the initial analysis a watched-file event for one folder's changed `lib.tn` changes that project's result id, the other folder's pull with its previous id still answers `unchanged`, an event for the same bytes is a cache hit (still `unchanged`), and a later event for the first folder's `lib.tn` changes its id while the second stays `unchanged`. |
| T56.8.115 | One function `leaf` called by `middle` which is called by `main`: the first call-hierarchy query of a generation reports one index built; repeated `prepareCallHierarchy`/`incomingCalls`/`outgoingCalls` at the same generation report the same build count and the same answers; a new front end reports one new build. The analysis index also answers exactly like the direct `Frontend` queries. |
| T56.8.116 | A `typednative` launch configuration for a package program builds with `tn build` (adding `-O2` when `release` is set) from the package root, derives `<package>/target/debug/<stem>.exe` (or `target/release/`), streams the build and program output, and ends with the program's exit code; `noBuild` skips the build, an explicit `executable` wins, a standalone program derives the executable beside its source, a non-`.tn` program is a launch error, and a `setBreakpoints` request is answered with unverified breakpoints. |
| T56.8.117 | A package with `src/main.tn` importing `src/lib.tn`: the first analysis reports at least two parse misses; a second analysis of the same text reports the same misses and more hits; editing only `lib.tn` reports exactly one new miss and the new symbol; an overlay of the root reports one miss, and removing the overlay returns to the cached disk text with no miss. Removing the import removes the helper from `workspace/symbol` and `Frontend::source_id` while its source remains in the map. |
| T56.8.118 | A client declaring `workspace.symbol.resolveSupport` sees `workspaceSymbolProvider.resolveProvider = true`; `workspace/symbol` returns a nested `WorkspaceSymbol` whose location is the URI only and whose `data` holds the URI and range; `workspaceSymbol/resolve` returns the same item with the full `Location` range, and the range equals the encoded one. A client without the capability receives flat `SymbolInformation` with the full location. |
| T56.8.119 | A dependency declaration rename is refused by default; after `workspace/didChangeConfiguration` sets `typednative.rename.outsideRootPackage`, the same rename succeeds without a restart, and a session `configure_rename` makes it succeed without a second `analyze_frontend` (the live front end's options are updated). |
| T56.8.120 | A package with `src/main.tn` importing `src/lib.tn`: the first analysis reports one type-cache miss; a second analysis of the same text reports the same misses and one hit (including a successful semantic lowering); editing one module reports exactly one new miss; reverting hits the retained entry. A second package with a dependency package also hits unchanged and misses after editing the dependency; the parse cache's `<prelude>` source stays stable. |
| T56.8.121 | A file whose function is marked `@deprecated` publishes W3202 at the call with `tags = [DiagnosticTag.Deprecated]`; the declaration line carries no diagnostic, and `tn explain W3202` returns a written explanation. |
| T56.8.122 | `tn build`/`tn run` of a plain LLVM source use the analysis path (the trace marker is present) and produce the program's output; a C-import build writes `.tn-generated`, the second build restores it from the persisted generation state; a `build.tn` target/action graph, a shared public ABI library and a `@test` body with a type error all run through the analysis path (the test body is blanked); `tn check` and the frozen C backend do not take the build path; a link failure for a declared but unlinked C library keeps its header note. |
| T56.8.123 | `Project`, `SharedParseCache`, `SharedTypeCache` and `Symbol` are `Send + Sync`; two independent `Project`s analyze successfully on separate threads; two projects sharing one parse cache and one type cache also analyze successfully on separate threads. |
| T56.8.124 | A `vscode-remote://` workspace root and document are accepted; `didOpen` publishes E0301 under the remote URI, the pull report carries it, hover/definition work, rename returns edits keyed by the remote URI, a full/ranged change updates the overlay, `didSave` keeps it and `didClose` clears the diagnostics and mapping. |
| T56.8.125 | `tn check --emit-abi` prints the manifest from the analysis result; `tn build --emit-abi` writes `<output>.tnabi` and still produces the executable; the same baseline succeeds; changing the signature without a major bump fails with E5314; each build step carries the analysis trace marker. |
| T56.8.126 | `tn check --trusted-report` prints `trusted <name>` from the analysis result after a successful front end; `tn lint context` reports the W5101 warnings and the `N exported parameter(s) of type ProcessContext` summary through the analysis front end; both carry the check/lint trace marker and not the build marker. |
| T56.8.127 | A body-only edit (same declarations and definition sequence) reuses the unchanged module's checked result; the merged front end reports the same diagnostics as a fresh analysis and lowers to MIR. A body that adds a local changes the crate-global `DefId` sequence and falls back; a declaration change falls back; a compilation using the synthetic `Result.map_error` prelude extension still lowers after the edit. |
| T56.8.128 | `tn build --trusted-report` prints `trusted <name>` from the analysis result, still builds and runs the program, and carries the build/run trace marker; `tn run --trusted-report` prints the same listing and runs the program once. |
| T56.8.129 | The engine search takes the configured path, `PATH` and the LLVM directories; the native launch names the built executable with its arguments, environment and `stopOnEntry`. Optimized debug builds preserve real source stops; unavailable optimized locals are reported truthfully (Phase08 section5.8). |
| T56.8.130 | Native debug builds preserve source locations, lexical scopes and supported scalar/aggregate/string descriptions through the canonical emitted layout. Actual native stop/step/variable/thread and VS Code DAP checks validate available engines; object metadata alone is not runtime evidence. |
| T56.8.131 | Folder moves rewrite nested imports without matching sibling prefixes; a multi-project batch returns all edits; `didRenameFiles` preserves open unsaved buffers, refreshes imported definitions and moves their source URIs without another text edit. |
| T56.8.132 | Remote file, nested-folder and workspace-root renames preserve dirty imported bodies and queryability at new URIs before/after replacement snapshots and folder-membership changes. Old URI results clear, stale snapshots cannot revive them, local controls stay valid and cross-provider/read-only pairs produce no unauthorized edits. |

<a id="P56.8.2"></a>

Analysis-side cases (already covered by `crates/analysis` and extended here): the overlay of the root
and a discovered module, same-text/different-text, package and single-file modes, `import c` and the
in-process cache, and the parity characterization against `tn check`. The LSP tests are protocol
tests over an in-memory transport plus the pure request handlers; the VS Code extension has a manual
smoke in the Extension Host.

<a id="P56.8.3"></a>

The gates are manual (Phase 00 rev 4): the compiler workspace fmt/clippy/tests/corpus, the `tools`
workspace build/test, the TypeScript compile and the VS Code smoke. The latency record (Section 9.1)
is updated with each F1 run.

## 9. Decisions

<a id="P56.9.1"></a>

**Decision matrix.**

| ID | Decision | Alternatives rejected | Consequence |
|---|---|---|---|
| D1 | LSP first; DAP/REPL are later separate designs | One combined tooling phase | The editor path ships first; the analysis API is reusable |
| D2 | `crates/analysis` is the compiler-side API; `tools/lsp` and `editors/vscode` are separate | Put the server inside `driver` | The compiler workspace stays zero-dependency |
| D3 | One worker thread owns the `!Send` compiler state; only owned data crosses | Parallel analysis for v1 | No `Rc` crosses threads; parallel analysis is a recorded deferral |
| D4 | Full document sync | Incremental sync | Simpler and correct; incremental sync is F2+ |
| D5 | Staged front-end/semantic publication with a generation counter | One blocking analysis | Fast diagnostics; stale results cannot be published |
| D6 | Queries are table-derived; rename never searches text | Text-based rename | Shadowing and categories are `DefId`-correct |
| D7 | Rename v1 is locals/parameters only | Broad rename first | The exact-span categories are safe; F3 (D15) extends to fields/types/imports |
| D8 | UTF-16 positions (the LSP default) | UTF-8 | Editor-native positions; conversions are tested |
| D9 | No codegen/link/C toolchain in the server | Reuse the build pipeline | The server mirrors `tn check`, not `tn build` |
| D10 | No new compiler diagnostic code | LSP-specific compiler codes | The command line and editor stay one diagnostic vocabulary |
| D11 | F2 symbols come from the AST, not a second index | A new symbol table | One source of declaration spans; discovered modules are covered by filtering `span.src` |
| D12 | Semantic tokens are lexer tokens colored by resolved definitions | Spelling heuristics or a second lexer | Unresolved names are skipped rather than miscolored; the token list cannot disagree with resolution |
| D13 | Inlay hints start with unannotated `let`/`const` bindings; rev 16 adds parameter-name and `for`/`match` binding hints | Parameter-name and call-site hints in F2 | The recorded binding type is authoritative; rev 16 reads the checker's recorded call target/parameter names and the recorded `for`/pattern binding types, without a second signature index |
| D14 | Completion is scope-approximate (declared before the cursor, enclosing function) | A full flow-sensitive scope analysis | No new compiler analysis; later declarations are excluded and shadowing prefers the nearest binding |
| D15 | F3 rename covers fields, types, variants, free functions, consts, globals, generic params, local statics and import aliases | All `DefKind`s at once | Methods need interface-slot work; type aliases are not `Def`s; overloads need group identity; `extern` and `@repr`/`@symbol` names are refused as external ABI. Rev 11 makes a plain method, a `type` alias and an overload group/member renameable; rev 12 follows a slot-connected method across the component (D27) |
| D16 | A declaration rename leaves an explicit alias and its `via_alias` uses untouched; an alias rename edits only that alias and its uses | Rename every use of the target, including alias uses | The alias is an independent local name; `UseSite.via_alias` makes the distinction non-textual |
| D17 | Cross-module edits are limited to the root package and real source files | Edit stdlib/dependency sources | The editor never rewrites another package's sources; a non-exact or generated span refuses the whole edit |
| D18 | Code actions are computed from the server's own diagnostics; the original six fixes are single-file and only the E4305 visibility fix edits the declaration's file (rev 47, D40) | Trust the client's diagnostics; a cross-file fix for every diagnostic | No stale/filtered trigger; a fix edits the declaration only when the compiler's note names it, and every other fix stays in the requested file |
| D19 | W3201's action reuses the compiler's unique suggestion; no diagnostic schema change | Add a generic diagnostic suggestion field | The warning already computes the candidate; the AST supplies `Attribute.name_span` |
| D20 | `prepareRename` is advertised and mirrors the rename refusals (rev 5) | Add prepare without the rename checks | Prepare must not open a box that `rename` then refuses; one shared resolution keeps the decision identical |
| D21 | Method completion is table-derived and activation-aware (rev 6) | A textual scan, a second method index, or offering every extension regardless of import | The completion query reads the same method/extension tables a call resolves; an inactive pack cannot suggest a call the checker would refuse; compiler-builtin methods are listed explicitly, not guessed |
| D22 | References and highlights are projections of the existing use index (rev 7) | A second reference index, a textual search, or a per-use access-mode table | `references` reports exactly the identifier-exact uses plus the declaration on request; a coarse span and a synthetic/generated source are omitted, an alias-bound use is included, and highlights stay `Text` because the index has no access mode |
| D23 | Signature help reads the checker's selected declaration and its declared `fn_sigs`/`fn_param_defs` (rev 8) | A textual parameter scan, a second signature index, or listing every overload candidate | The label cannot disagree with the call the checker accepted; a generic declaration shows its declared types, a method omits its receiver, and one selected signature is returned rather than a candidate list |
| D24 | Formatting is the compiler's `pretty::format_crate` over the buffer, returned as one whole-document edit (rev 9) | A second formatter for the editor, incremental edits, or consulting `FormattingOptions` | The editor and `tn fmt` cannot disagree; comments and directives are preserved by the one formatter; a parse error yields no edit instead of a partial rewrite |
| D25 | Workspace symbols are a projection of `document_symbols` over the compilation's files with a fuzzy/camel-case ranking (rev 10, extended by rev 17) | A second cross-module symbol index, incremental updates, or no ranking at all | The answer cannot disagree with the outline; no new state is built; the rank is a pure function of the query and the name (exact, prefix, word-boundary run/abbreviation, substring, gap-tolerant subsequence, ties by gaps/name/path/position), so it is deterministic. Rev 61 adds the LSP 3.17 resolve split for clients that advertise it; the ranking and projection are unchanged |
| D26 | Method rename recognizes a slot-connected method (rev 12 follows it, D27); a type alias is resolved from the AST plus `Resolution::type_alias_uses`; an overload member is identified by `Resolution::overload_groups` with its AST member span (rev 11) | Follow an interface/virtual slot, give a type alias a `DefId`, or add a second overload index | Following a slot means editing every declaration that fills it (interface contract/default, overrides, implementers), which needs slot identity; an alias has no `Def` by the Phase 03 rev 31 decision, so its declaration and uses are the only records; the group membership table already keys members by `DefId` |
| D27 | A method rename follows the whole connected interface/virtual slot component; a dynamic interface/bound call is a use of the contract/default declaration (rev 12) | Refuse a slot-connected method, rename only the selected declaration, or add a separate slot identity table | A slot is filled by every declaration conformance matches; editing one leaves the others bearing the old name and breaks conformance. The existing `interfaces`, `impls`, `interface_closure`, `virtual_defs`, `vtable_slot` and `vtable_entries` tables already identify the component, and the use index can record the contract declaration at a dynamic call |
| D28 | Module-member completion projects a module's `ExportMap` over the existing `ModuleGraph` (rev 13) | A second module index, a textual scan, or parsing a multi-segment path backwards | The export map is the same set the resolver binds, so completion cannot offer a private or non-exported name; one lookup by the imported module path is enough, and the typed prefix is the only context needed |
| D29 | One shared nominal-aware type text feeds hover, completion, inlay hints and signature help; signature help returns the overload-group candidates with the selected index (rev 14) | Per-query type display functions, or a single selected signature only | A reader sees the type they wrote (`Point`) everywhere, not the compiler's kind label; the checker already records the selected overload member, and the group membership is `Resolution::overload_groups`, so listing the candidates adds no second index |
| D30 | References keep one location per node, preferring the exact record over a coarse one; highlights classify assignment targets `Write` and other value/field/storage uses `Read` (rev 15) | Filter out coarse uses, or add an access-mode field to every `UseSite` | A coarse use still points at the occurrence (its enclosing span), and preferring exact avoids duplicates without rejecting real coarse records; the AST assignment targets are query-layer data, so no compiler analysis or language rule changes |
| D31 | Parameter hints read the checker-selected call's `fn_sigs`/`fn_param_defs` and skip a self-naming argument; `for`/`match` binding hints read the binding type the checker records at the statement/pattern node (rev 16) | A textual parameter scan, a second signature index, or re-deriving every pattern binding type in the query | The hint cannot disagree with the call the checker accepted; one selection rule already feeds signature help, and recording the `for`/pattern binding type is query data that changes no language rule |
| D32 | The outside-root rename and the shared-implementer split are opt-in `initializationOptions`, both defaulting off (rev 18) | Always refuse outside the root, always join unrelated same-name interfaces, or split silently | Editing a dependency's files and duplicating a method are invasive, so the default stays the safe rev 12 behavior; the split keeps conformance by giving each interface its own method, and an ambiguous implementer selection is refused instead of guessed |
| D33 | Range formatting is a line-hunk projection of the whole-buffer format, and `FormattingOptions` changes only the indentation unit and the final newline (rev 19) | Formatting a fragment with its surrounding context, a second formatter, or changing the canonical style | The compiler formatter is the one source of canonical text; the diff can return only the changed hunks without a fragment parser, and the defaults stay byte-identical to `tn fmt` while the editor's tab/newline choice is honored |
| D34 | Pull diagnostics reuse the pushed analysis set and the analysis generation as the result id; push remains available (rev 20) | A second diagnostic computation for pull, or replacing push with pull only | The two transports cannot disagree; the generation is a free, monotonic result id, and keeping push supports clients that do not implement 3.17 pull diagnostics |
| D35 | The call hierarchy resolves every call through the checker's selected target; rev 21 answered each request with a direct AST walk, superseded by D51 (rev 58) | A textual search, or a second, independently resolved call graph | The selected target is the one signature help and inlay hints use, so the edges cannot disagree with the checker. Rev 58 keeps that resolution but materializes it once per generation instead of per request |
| D36 | The `.vsix` bundles the server and the extension prefers it only when `typednative.server.path` is the default (rev 22) | Always require a server on `PATH`, or always use a bundled binary | A configured path is an explicit user choice and must win; the bundled binary makes the package usable without a separate build, and one package carries one platform's server because the server is a native executable |
| D37 | Multi-root is an active-folder switch: every folder is registered, but one project is analyzed at a time (rev 23) | A second session per folder and merged diagnostics/queries | A project's analysis owns its `Frontend` and diagnostics; switching on the edited file gives real multi-root navigation without a second analysis pipeline. Simultaneous per-folder compilations are a larger change (per-session generations, merged workspace symbols/diagnostics) and are deferred (superseded by D48, rev 54) |
| D38 | Navigation is a projection of the definition, conformance, inheritance and interface tables; the standard library is a read-only virtual document, and type hierarchy is dynamically registered when the pinned protocol crate lacks the static field (rev 33) | A second symbol/conformance index, treating `<stdlib:...>` as null, or skipping type hierarchy because `lsp-types` 0.94.1 has no field | The editor sees the same declarations, implementers and class/interface relations the checker uses; go-to-definition in the library opens the embedded source without a writable path; dynamic registration with a document selector is the protocol's supported path and is tested |
| D39 | A numeric inlay hint is the checker's recorded conversion (`CheckResult::numeric_coercions`) and the recorded operator result type; no second inference (rev 46) | Re-deriving a widening from the source text or showing a type on every arithmetic expression | The checker already decides each conversion and rewrites the HIR through `Convert`; a hint that repeated that decision could disagree with the compiled program, and a hint on a same-type `i32 + i32` would be noise. The conversion is shown where it happens and the result only when an operand was converted |
| D40 | The E4305 quick fix reads the compiler's "not exported" note span and the declaration's AST item; it inserts `internal` for a same-package use and `export` otherwise (rev 47) | Guessing the declaration from the diagnostic message, exporting every private declaration, or refusing a cross-file edit | The note is the compiler's own location; the AST item carries the name and the exact keyword offset. `internal` is the narrowest visibility that fixes a same-package import, while a dependency package needs `export`. The quick-fix model carries span edits, so grouping them by real file needs no second index and the deferred payload stays one `WorkspaceEdit` |
| D41 | The Test Explorer is a client-side lexical `TestController`; a run is one `tn test <file> --filter <display> --exact` process per selected test (rev 48) | A server test protocol, a persistent test index, or one process for the whole selection | The compiler already owns discovery, validation, building, execution and the pass/abort classification, so the editor only needs the display names and an exit code; a lexical scan populates the tree without a second IPC surface, and one process per test makes each item's result independent and the output attributable. An invalid placement still surfaces as the compiler's E3208 on run |
| D42 | Discovery/argument logic is unit-tested with `node:test`; rev80 adds a separate real Extension Host smoke using installed VS Code and an isolated profile/workspace | A GUI host as the only gate, a downloaded test runtime dependency, or treating mocked API checks as a real host run | Pure tests cover lexical names and invocation details; the real host checks actual provider wiring, untitled lifecycle and restart. The isolated native host can require execution outside a process sandbox; visual Test Explorer/debugger inspection remains manual |
| D43 | A diagnostic explanation is a `typednative-doc:` virtual document served by the server's `typednative/explain`, not an external URL (rev 49) | A website URL that does not exist, a `command:` link, or no `codeDescription` | The explanation table is offline and compiler-owned; a custom document opens read-only in the editor and cannot 404. The URI is attached only for a code with an entry, and the same table backs `tn explain <CODE>`, so the command line and the editor cannot disagree |
| D44 | A full workspace pull analyzes each folder's project input, then each uncovered `.tn` file as its own input, and caches the result per generation (rev 50) | One analysis per `.tn` file for every pull, a second persistent index, or keeping the last-active-analysis-only report | A package analysis already covers its imported modules, so re-analyzing every file would repeat the same work; analyzing only the uncovered files gives every workspace file a report without a second compiler state. The generation-keyed cache makes a repeated pull cheap, and the active project is untouched. The remaining cost (one analysis per folder plus one per uncovered file) is recorded as a pull-time operation |
| D45 | An overload-group call that selected a member is a `UseKind::OverloadCall` reference to it; a member rename replaces it with the member name only in the member's own source file (rev 51) | Editing every group call (which may not have the member name in scope), editing none (the reference gap), or changing the group name | The checker already selects the member; the call's text is the group name, so a direct-name edit is valid only where the member is in scope. A cross-module group call may reach an exported group with a private member, so it stays a reference. `references` and highlights list the call in both cases, and a group call that selected another member is never attributed to this one |
| D46 | Rev80 supersedes the rev52 process-wide flag: one token per project/generation, bound to the compiler worker thread and cancelled only through the current progress owner | Thread interruption/kill, one global flag shared by concurrent projects, or passing a token through every compiler API | Existing polling sites read the scoped token. Another project or a later generation cannot clear/inherit cancellation. A cancelled parser prefix is never cached. Ordinary edits retain coherent completion fallback through generation gating; rev81 samples checkpoints inside large items/passes and unwinds before partial products enter caches |
| D47 | An untitled buffer is a virtual project at an absolute, never-written path under the system temporary directory; every result maps back to the original URI (rev 53) | Writing a real temporary file, using the URI text as a compiler path, or requiring a save first | The overlay already needs a path key; a reserved absolute path keeps every existing analysis/query signature unchanged, and `Project::new_virtual` skips manifest discovery so the buffer cannot inherit a package above it. The URI map is the only protocol-side addition, and close removes both the overlay and the map |
| D48 | Every workspace folder has its own worker thread, `Session`, overlay and generation; diagnostics are merged and queries route by file (rev 54) | One global session switched per folder, one session per file, or a single merged session | A folder's `Frontend` is `!Send` but independent, so one thread per folder gives true simultaneous analyses without serializing on one worker. Per-project diagnostics are the unit of replacement, so analyzing one folder cannot clear another's diagnostics; routing by the longest folder prefix (then the active folder for a dependency or the default for untitled) uses the same file paths every query already has. The single work-done token is shared; rev80 scopes cancellation to its owning project/generation |
| D49 | A document pull coordinates the other files of the same project through `relatedDocuments`, keyed by the project's publication generation (rev 55) | A workspace-wide related map on every document, a second request per file, or a custom range-diagnostic request | LSP 3.17 already carries related documents; a project's published file set is the unit the checker actually coordinates, and the per-project generation is the same id that invalidates the document. Other folders stay independent; the range request is D50 |
| D50 | A custom `typednative/diagnosticsInRange` filters the requested document's project publication by UTF-16 half-open intersection and a cursor query (rev 56) | An invented range field on the standard pull, a workspace-wide range filter, or recomputing diagnostics for the range | LSP 3.17 pull has no range parameter; the published ranges are already UTF-16 and the project publication is the same set push/pull use, so filtering is exact and cheap. A cursor query matches the containing diagnostic; a malformed or reversed range is `InvalidParams` |
| D51 | One `CallHierarchyIndex` per analysis generation, owned by the session and reused by `prepare`/`incoming`/`outgoing` (rev 58) | Walking the AST per request, or a persistent cross-generation call graph | The front end already has every declaration and every checker-selected call target, so one pass can own the graph; keying it by the generation keeps it coherent with the front end and makes repeated requests cheap. A new generation (or a cancel/input/options change) discards it, so no stale edge survives an edit and no disk cache is needed |
| D52 | The `typednative` debug configuration is a launch-only inline DAP adapter that builds with `tn` and runs the executable; breakpoints are answered unverified and stepping/variables/attach stay out of scope (rev 59) | Shipping a full DAP debugger in this extension, delegating to an external native debugger, or a configuration that only runs `tn run` without the executable | `tn build` publishes a known executable (`target/<debug\|release>/<stem>.exe` in a package), so the client can launch exactly what the compiler produced and stream its output; the inline adapter is small and needs no separate process. A full source-level debugger needs its own design, as the phase already records, so the launch contract deliberately promises no breakpoint semantics |
| D53 | The persistent cache stores pristine parsed ASTs keyed by source path + content hash + `partial_moves`, with stable `SourceId`s and a node-id high-water mark; the whole-crate type check still reruns (rev 60) | Caching the whole `Frontend`/`CheckResult`, caching type results per file, or reparsing every module on each generation | A per-file parse is independent of the rest of the crate and is the stage a cache can safely reuse. `CheckResult`, `TypeTables` and `UseIndex` are not `Clone`, and a crate-wide check depends on every import, so a type cache needs an incremental query design (the Phase 29 optimization) rather than a value cache. Stable IDs and pristine AST clones are what make reuse sound; `reachable_sources` keeps stale map entries out of the queries |
| D54 | `workspaceSymbol/resolve` uses the LSP 3.17 URI-only nested symbol for resolving clients and keeps flat `SymbolInformation` for the rest; the resolve reads only client-preserved `data` (rev 61) | Resolving by re-querying the analysis, a server-side symbol store keyed by an opaque id, or always returning flat symbols | LSP 3.17 clients explicitly advertise resolve support; the range is already computed by the outline projection, so encoding it in `data` makes resolve stateless and cheap. A server-side store would need invalidation per generation, and flat symbols remain the compatible path for clients without the capability |
| D55 | A live rename-option change updates the server options, every session and the already-analyzed front end, then schedules the ordinary refresh (rev 62) | Waiting for the next analysis before a rename sees the new opt-in, restarting the worker, or not refreshing at all | Rename is a query-time decision; updating the cached front end makes the new value effective immediately, while the refresh keeps the next generation coherent. Restarting the worker would drop caches and is unnecessary; skipping the refresh could leave a front end created before the change with stale values after it is replaced |
| D56 | The type cache stores a whole coherent `FrontendData` keyed by the compilation's source hashes, type-affecting options and a deterministic package hash; the unit is the compilation (rev 63) | Per-module checker results, a disk cache, or caching only diagnostics | The checker's tables are crate-wide and the front end is not designed to merge independent module results, so the compilation is the smallest sound unit. Cloning a coherent `FrontendData` is cheaper than re-resolving and re-checking it, and the key makes invalidation exact. Per-module reuse needs an incremental query design, recorded as future work; rev 70 adds the body-only reuse under D61 |
| D57 | A W3202 (use of a `@deprecated` declaration, Phase 32 rev 12) is published with `DiagnosticTag.Deprecated`; W0302 keeps `Unnecessary` and the tag list is built from both flags (rev 64) | Inventing a deprecation diagnostic in the LSP, reusing `Unnecessary`, or tagging the declaration instead of its uses | The compiler owns the deprecation source and the use sites; the protocol layer only maps the code it already receives. `Unnecessary` would hide code as ineffective, which a deprecated declaration is not, and tagging the declaration would mark the place to keep rather than the place to migrate |
| D58 | `tn build`/`tn run` run the ordinary source-only path's front end and semantic stages through `analysis::Project`, sharing the persisted `GenerationState` and the native-test text filter; build actions, codegen and linking stay in the driver (rev 65) | Duplicating the front end in the driver, moving codegen into `analysis`, or running the analysis only for `check` | The analysis crate is the compiler-side API and must not depend on `codegen-*`, `link` or the driver, so the split keeps the semantic result reusable while the driver keeps the execution surface. Sharing the generation state closes the generated-namespace gap without moving action execution; a `build.tn`/action graph executes first and is then analyzed. The manifest/baseline helper reads the checked tables and is shared by both pipelines. The ordinary `tn check` (with `--emit-abi`/`--trusted-report`) and `tn lint context` also run through the analysis result, through the same shared report helpers. The old pipeline remains only for the surfaces that need it (dumps, `tn lint trusted`/an unknown lint, the explain surfaces, `--keep-native-tests` and the frozen C backend). `--trusted-report` is answered from the analysis result for `check`, `build` and `run`. |
| D59 | `Symbol` is `Arc<str>` and the shared parse/type caches are `Arc<Mutex<...>>`, making `Project` `Send + Sync` (rev 66) | Keeping `Rc<RefCell<...>>` and adding a separate thread-local analysis copy, or interning symbols first | `Arc`/`Mutex` is the minimal change that preserves the existing aliases and cache semantics while making the compiler state movable across threads. An integer interner is a later optimization behind the same alias; copying the analysis state per thread would duplicate the cache and diverge from the build path. Per-folder scheduling stays a separate LSP decision. |
| D60 | Every non-`file:` client URI is a virtual document keyed by a client URI <-> virtual analysis path map; the server never reads or writes a remote filesystem (rev 67) | Requiring remote URIs to be mirrored to local files, or implementing a remote filesystem provider first | The LSP already receives every open document's text; assigning a never-written `.tn` path reuses the untitled virtual-project path and the existing overlay/query/rename machinery. A remote filesystem provider would add I/O and protocol surface without enabling any operation the text-based model cannot serve. Sibling imports and workspace-wide remote enumeration remain explicit future work. |
| D61 | A body-only edit reuses the unchanged modules' checked results when the per-source declaration fingerprint, the resolved definition sequence, the package structure and the parse-cache identity match; the checker validates its declaration-phase `TyCtx` prefix before adopting the cached suffix (rev 70) | Treating every source edit as reusable, merging independently checked module results, or caching only diagnostics | The checker's tables are crate-wide, but its declaration phase is deterministic: if the declarations and the definition order are identical, the cached tables and `TyCtx` ids are valid. Reusing the unchanged bodies avoids the whole-crate body check on the dominant editor edit while keeping a full-check fallback for any change that moves a crate-global `DefId` (locals and parameters included). The parse-cache identity keeps cached `NodeId`s from being replayed against different nodes. |

<a id="P56.9.2"></a>

**Latency.** The target is the F0b measurement as a lower bound: at 12,001 lines / 2,000 functions
the release example measured a 77.4 ms front end and 201.6 ms full analysis on simple bodies. F1
records the actual `initialize`/front-end/semantic/service latency on the same machine; a real-code
fixture is added before the numbers are treated as acceptance criteria.

## 10. Work order

<a id="P56.10.1"></a>

| Step | Work | Gate |
|---|---|---|
| W1 | This Specification, Phase 29 rev 7, index/roadmap/status synchronization | `check_status.py` |
| W2 | `tools/` workspace, pinned `tower-lsp`/`tokio`/serde/lsp-types, root `exclude` | `tools` build |
| W3 | Analysis re-exports and `Frontend::source_id`; span file iterator; tests | compiler fmt/clippy/test |
| W4 | UTF-16 position conversion, overlay/session, worker thread, generation gating | unit tests |
| W5 | tower-lsp adapter: capabilities, lifecycle, diagnostics, hover, definition, rename | protocol tests |
| W6 | VS Code client, grammar, configuration, commands | `npm run compile`, Extension Host smoke |
| W7 | Latency record and F1 documentation/status | status and ledger |
| W8 | F2a: `Frontend::document_symbols`, the `documentSymbol` capability and the outline test | analysis + protocol tests |
| W9 | F2b: `Frontend::semantic_tokens`, the legend/encoding and the token test | analysis + protocol tests |
| W10 | F2c: `Frontend::inlay_hints`, the `inlayHint` capability and the type-hint tests | analysis + protocol tests |
| W11 | F2d: `Frontend::completion`, the `completion` capability and the three context tests; F2 documentation/status | analysis + protocol tests |
| W12 | F3a: Phase 01 rev 25 spans and Phase 02 rev 9 exact/alias-aware uses; parser/resolver/checker tests | compiler fmt/clippy/test |
| W13 | F3b: `Frontend::rename_plan`, the LSP rename mapping, cross-module/import/alias tests and refusals | analysis + protocol tests |
| W14 | F3c: `Frontend::code_actions`, the `codeActionProvider` capability, the six fixes and their tests | analysis + protocol tests |
| W15 | F3 documentation/status: this rev 3, the status file, design/plan and the README/roadmap synchronization | `check_status.py` |
| W16 | F3 follow-up, rev 5: `Frontend::prepare_rename`, the `prepareProvider` capability, the worker/session query, the success/`null`/refusal tests and the documentation/status synchronization | analysis + protocol tests, `check_status.py` |
| W17 | F2 follow-up, rev 6: member method candidates in `Frontend::completion` (inherent/`implements`/inherited/interface/default/active-extension/bound/builtin), the session/protocol assertions and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W18 | v1 follow-up, rev 7: the `references` and `documentHighlight` queries over the use index, the two capabilities, the worker/session/server mapping, cross-file/ordering/declaration/edge tests and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W19 | v1 follow-up, rev 8: `Frontend::signature_help` (the innermost call, selected declaration, declared parameter text and active index), the `signatureHelpProvider` capability, the worker/session/server mapping, the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W20 | v1 follow-up, rev 9: `analysis::format_source` (parse, trivia, `pretty::format_crate`), the `documentFormattingProvider` capability, the worker/session/server mapping, the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W21 | v1 follow-up, rev 10: `Frontend::workspace_symbols` (flattened outline, query filter, container), the `workspaceSymbolProvider` capability, the worker/session/server mapping, the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W22 | v1 follow-up, rev 11: method, type-alias and overload rename in `Frontend::rename_plan` (the slot-connected refusal, the AST alias declaration with same-source uses, the overload group/member edits, the method-over-`Self` target), the analysis/session tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W23 | v1 follow-up, rev 12: the connected interface/virtual slot in `Frontend::rename_plan` (the interface closure, implementer methods, shared-implementer interfaces and the class vtable slot), the dynamic-call use records in `ty`, the analysis/session tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W24 | v1 follow-up, rev 13: module-member completion in `Frontend::completion` (the module import/alias/root path lookup and the `ExportMap` projection), the analysis/session tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W25 | v1 follow-up, rev 14: hover documentation, the shared nominal-aware `typetext` module and the overload candidate list in `Frontend::signature_help`, the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W26 | v1 follow-up, rev 15: coarse reference spans and `Read`/`Write` document highlights (`Frontend::reference_spans`/`document_highlights` and the AST assignment-target set), the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W27 | v1 follow-up, rev 16: parameter/call-site hints and `for`/`match` binding hints (`InlayKind::Parameter`, the expression walk in `inlay.rs`, and the checker's `for`/pattern binding type records), the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W28 | v1 follow-up, rev 17: fuzzy/camel-case workspace-symbol matching and ranking (`match_score`, `word_start_gaps`, `is_word_start` in `symbols.rs`, and preserving the ranked order in `Session::workspace_symbols`), the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W29 | v1 follow-up, rev 18: the `rename_outside_root_package`/`rename_split_shared_implementers` analysis options and `initializationOptions`, the split plan/duplication in `rename.rs`, the session/worker/server plumbing and the VS Code settings, the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` + `npm run compile`, `check_status.py` |
| W30 | v1 follow-up, rev 19: range formatting and `FormattingOptions` (`format_source_with_options`, the session line diff/`formatting_with`, the worker/server range request and the capability), the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W31 | v1 follow-up, rev 20: pull diagnostics (`diagnosticProvider`, the server's stored analysis set/result id, `textDocument/diagnostic` and `workspace/diagnostic`), the protocol tests and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W32 | v1 follow-up, rev 21: the call hierarchy (`hierarchy.rs`, the `method_use_defs` query table, the session/worker/server plumbing and `callHierarchyProvider`), the analysis/session/protocol tests and the documentation/status synchronization | analysis + `tools` tests, `check_status.py` |
| W33 | v1 follow-up, rev 22: the packaged `.vsix` (`scripts/package-server.mjs`, the `package` script, `.vscodeignore`, the bundled-server lookup and the VS Code README), the packaging run and the documentation/status synchronization | `npm run package`, `npm run compile`, `check_status.py` |
| W34 | v1 follow-up, rev 23: multi-root workspaces (`workspace_roots`/`project_input`/`folder_for`/`switch_to_folder`, the workspace-folders capability, `did_change_workspace_folders` and the switch test), the protocol test and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W35 | v1 follow-up, rev 24: the `.vsix` carries the extension's runtime dependencies (`vscode-languageclient` and its transitive dependencies are packaged; `scripts/verify-package.mjs` checks the client, the dependency and the platform server), the packaging run and the documentation/status synchronization | `npm run compile`, `npm run package`, the extracted-archive resolution, `check_status.py` |
| W36 | v1 follow-up, rev 25: the native/type/attribute member model (`crates/analysis/src/members.rs`), the AST member/attribute walk (`ast_walk.rs`), the completion/hover wiring and the hover polish, with the analysis tests and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W37 | v1 follow-up, rev 26: `analysis::folding` (lexical folding ranges), `Frontend::type_definition`, the session/worker/server wiring and capabilities, with the analysis and session tests and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W38 | v1 follow-up, rev 27: `analysis::lens`, the session/worker/server code lens wiring, the extension task provider and lens commands, with tests and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `npm run compile`, `check_status.py` |
| W39 | v1 follow-up, rev 28: the typed-expression index (`expr_spans`), the faithful type text, the builtin table, vector/tuple/range members, the semantic-token precedence and the grammar/language-configuration fixes, with analysis tests and the documentation/status synchronization | `cargo test -p analysis`, `npm run compile`, `check_status.py` |
| W40 | v1 follow-up, rev 29: import completion and hover (`import_candidates`, `package_module_paths`, the path-segment hover) and the active-file input (`State::open_files`, `focus_file`, the close fallback), with the analysis/protocol tests and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W41 | v1 follow-up, rev 30: the diagnostic mapping (`protocol::Related`, `related_entries`, appended spanless notes, `relatedInformation` messages) and the analysis worker's 256 MiB stack, with the session/protocol tests and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W42 | v1 follow-up, rev 30: the whole-corpus parity sweeps (the LSP session against `Project::analyze` in `tools/lsp/tests/corpus.rs`, the analysis path against the old compiler pipeline in `crates/driver/tests/analysis_parity.rs`) and the E2603 source-order anchor fix, with the documentation/status synchronization | `tools` corpus test, `cargo test -p driver --test analysis_parity`, `cargo test -p ty`, `check_status.py` |
| W43 | v1 follow-up, rev 31: named-import export completion (`module_exports`, the on-demand module parse, the last-segment range, `package_module_file`) with analysis/session/protocol tests and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W44 | v1 follow-up, rev 32: the import completion contexts (group entries and aliases, auto-import with `additionalTextEdits`, the multi-segment module path) and the new completion contexts (struct-literal fields, variants, type positions, attribute arguments, snippets, contextual keywords), with analysis/session/protocol tests and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W45 | v1 follow-up, rev 32: the LSP completion protocol surface (`resolveProvider`, triggers `@`/`:`, `insertTextFormat`, `additionalTextEdits`, `completionItem/resolve`) and the package/server verification | `tools` tests, `npm run compile`, `check_status.py` |
| W46 | v1 follow-up, rev 33: navigation (`implementation_spans`, `prepare_type_hierarchy`/`supertypes`/`subtypes`, `selection_ranges`, `document_links`, `stdlib_source` in `analysis::navigation`), the virtual stdlib URI/content request and the VS Code content provider, with analysis/session/protocol tests | `cargo test -p analysis`, `tools` tests, `npm run compile`, `check_status.py` |
| W47 | v1 follow-up, rev 33: hover block/type documentation and the signature-help documentation, generic substitution and function-value cases, with analysis/session tests and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W48 | v1 follow-up, rev 34: inlay access/handle/closure labels, the manifest schema/snippets/status bar, the `fmt`/`lint`/`explain` tasks, problem matchers and `typednative.reanalyze`, with analysis/tools tests, `npm run compile` and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `npm run compile`, `check_status.py` |
| W49 | v1 follow-up, rev 35: semantic-token modifiers, range/delta, the import/type-alias/module-alias/native-member sources and the operator list, with analysis/protocol tests and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W50 | v1 follow-up, rev 36: `Resolution::module_alias_uses`, module-alias rename/prepare and the stdlib reference location, with analysis/session tests and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W51 | v1 follow-up, rev 37: the server argument parser, `Session::set_options`, the initialization/configuration merge and incremental `didChange`, with protocol/bin tests and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W52 | v1 follow-up, rev 38: the W0302 `DiagnosticTag.Unnecessary` mapping (`protocol::Diagnostic.unnecessary`, `to_lsp_diagnostic`), with the protocol test and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W53 | v1 follow-up, rev 39: the linear `coarse_line_hunks` fallback for a very large range-format diff, with the unit test and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W54 | v1 follow-up, rev 40: `watched_file_matters` and the filtered `didChangeWatchedFiles`, with the protocol/unit test and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W55 | v1 follow-up, rev 41: the deferred code-action payload (`CodeActionData`), `codeAction/resolve` and the capability, with the protocol test and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W56 | v1 follow-up, rev 42: the per-(generation, path) semantic-token cache, the range filter over it and the invalidation in `analyze_frontend`, with the unit test and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W57 | v1 follow-up, rev 43: `TypeSegment.args_span`, the exact split `>>` spans, the AST type-reference walk and the generic-delimiter token split, with the token test and the documentation/status synchronization | `cargo test -p analysis`, `cargo test -p parser`, `cargo test -p resolve`, `check_status.py` |
| W59 | v1 follow-up, rev 44: the `typednative/analysis` work-done token, the worker stage events, the progress begin/report/end, the generation ownership and the stdio progress/cancellation tests, with the documentation/status synchronization | `tools` stdio tests, `check_status.py` |
| W60 | v1 follow-up, rev 45: `Frontend::module_move_plan`, the `willRenameFiles` capability/handler, the session/worker plumbing and the analysis/protocol tests, with the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W61 | v1 follow-up, rev 46: the numeric-widening and promoted-operator inlay hints in `inlay.rs`, the analysis tests for a concrete and a generic expression, and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W62 | v1 follow-up, rev 47: the E4305 `internal`/`export` visibility quick fix, the per-file `CodeActionCandidate` and deferred `WorkspaceEdit`, the analysis/session/protocol tests, and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W63 | v1 follow-up, rev 48: the VS Code `TestController`, lexical `@test` discovery, the per-test `tn test --filter ... --exact` run profile, the `node:test` discovery/argument test, `npm run package` and the documentation/status synchronization | `npm test` (extension), `npm run compile`, `npm run package`, `check_status.py` |
| W64 | v1 follow-up, rev 49: the `diag::explain` table, `tn explain <CODE>`/`--list`, the LSP `codeDescription` and `typednative/explain`, the extension `typednative-doc` provider, the CLI/session/protocol/extension tests and the documentation/status synchronization | `cargo test -p diag`, `cargo test -p driver --test explain`, `cargo test -p analysis`, `tools` tests, `npm test`, `check_status.py` |
| W65 | v1 follow-up, rev 50: the full workspace scan (`workspace_sources`, per-folder input and uncovered-file analyses, the per-generation cache, the worker request and the `workspace_diagnostic` handler), the protocol test and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W66 | v1 follow-up, rev 51: the `overload_calls`/`overload_call_spans` check data, the `UseKind::OverloadCall` use-index entry, the same-source rename edit, the cross-module reference-only rule, the `UseIndex` source-order sort, the analysis/session tests and the documentation/status synchronization | `cargo test -p analysis`, `cargo test -p ty`, `tools` tests, `check_status.py` |
| W67 | v1 follow-up, rev 52: the `diag::cancel` flag, the parser/resolver/checker polls, the semantic-stage boundary checks, `Session::cancel`, `WorkerEvent::AnalysisCancelled`, the `window/workDoneProgress/cancel` handler and end message, the pause test hook, the analysis and stdio tests, and the documentation/status synchronization | `cargo test -p analysis -p diag -p parser -p resolve -p ty`, `tools` tests, `check_status.py` |
| W68 | v1 follow-up, rev 53: `pkg::resolve_synthetic`/`Project::new_virtual`, `Session::set_virtual_input`, the worker request, the untitled path/URI maps, the `document_path`/`open_document_path` helpers, the URI-aware protocol converters, the close clear, the analysis/session/protocol tests, and the documentation/status synchronization | `cargo test -p pkg -p analysis`, `tools` tests, `check_status.py` |
| W69 | v1 follow-up, rev 54: one worker and `Session` per folder, per-project overlays/generations/diagnostics, merged publications and pull state, path-routed queries, merged workspace symbols, the folder add/remove workers, the merged-overlay workspace scan (`Overlay::merge`/`workspace_diagnostics_with`), the multi-root protocol tests, and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `check_status.py` |
| W70 | v1 follow-up, rev 55: per-project diagnostic result ids, the coordinated `relatedDocuments` map in a document pull, the provider-identifier guard, the protocol test and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W71 | v1 follow-up, rev 56: the custom `typednative/diagnosticsInRange` request, the UTF-16 half-open intersection (including a cursor), the `experimental.typednative.diagnosticsInRange` capability, the custom-method registration, the unit and protocol tests, and the documentation/status synchronization | `tools` tests, `check_status.py` |
| W72 | v1 follow-up, rev 57: the persistent per-project analyzed-source hash cache (`analysis::content_hash`/`file_content_hash`, `Session::source_hashes`, the worker `Sources` event), the per-file `didChangeWatchedFiles` invalidation with `Change::RefreshProject`, the two-folder protocol test, and the documentation/status synchronization | `tools` tests, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W73 | v1 follow-up, rev 58: the owned `CallHierarchyIndex` (`build`, `entry_at`, `entries_for`, `incoming`, `outgoing`, `Frontend::prepare_call_hierarchy_with`), the session's one-index-per-generation cache and its build counter, the server/worker test seam, the analysis parity test and the protocol reuse test, and the documentation/status synchronization | `cargo test -p analysis`, `tools` tests, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W74 | v1 follow-up, rev 59: the `typednative` debugger contribution, the pure launch helpers (`buildArguments`, `packageRootFor`, `executableFor`, `defaultLaunchConfiguration`), the inline launch adapter and registration, the `TypedNative: Debug Program` command, the extension unit tests, and the documentation/status synchronization | `npm run compile`, `npm test`, `npm run package`, `check_status.py` |
| W75 | v1 follow-up, rev 60: `SourceMap::intern` and the name index, `ParseCache`/`ParseCacheStats` and `discover_with_semantics_and_cache`, the `Project` cache and cache-backed root/discovery, `FrontendData::reachable_sources` and the query filters, the session-owned cache and the analysis/session cache tests, and the documentation/status synchronization | `cargo test -p analysis -p resolve -p span`, `tools` tests, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W76 | v1 follow-up, rev 61: the `tower-lsp-server` 0.22 / `lsp-types` 0.97 migration, the `Uri`/`UriExt` and verbatim-path URI handling, the resolve capability, the nested `workspace/symbol` response and `workspaceSymbol/resolve` handler, the flat-client fallback, the protocol test and the documentation/status synchronization | `tools` tests, `cargo clippy`, `cargo fmt --check`, `check_status.py`, the installed probe |
| W77 | v1 follow-up, rev 62: `Session::configure_rename` updating the live front ends, the session test that renames a dependency without a second analysis, the protocol test that enables the opt-in through `workspace/didChangeConfiguration`, and the documentation/status synchronization | `tools` tests, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W78 | v1 follow-up, rev 63: the `TypeCache`/`TypeCacheStats` and the compilation fingerprint, the `Clone` derives on `FrontendData` and its tables, `Project::with_caches`, the lookup/insert in `analyze_frontend`, the stable `<prelude>` interning, the session-owned cache, the single-package/dependency/session tests, and the documentation/status synchronization | `cargo test -p analysis -p resolve -p span -p ty`, `tools` tests, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W79 | v1 follow-up, rev 64: the `deprecated` diagnostic flag, the W3202 `DiagnosticTag.Deprecated` mapping in `to_lsp_diagnostic`, the protocol test, the W3202 explanation, and the documentation/status synchronization with Phase 32 rev 12 | `tools` tests, `cargo test -p driver --test ui`, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W80 | v1 follow-up, rev 65: the shared `GenerationState` and `text_filter`/`prune_generated` in `AnalysisOptions`, the loader/root filtering and shared generation plumbing in `analysis`, the `build_analysis` driver path, the shared `emit_llvm_and_link`/`validate_entry`/`import_symbols`/`run_built_program` helpers, `crates/driver/tests/f0b.rs`, and the documentation/status synchronization | `cargo test -p driver --test codegen`, `crates/driver/tests/f0b.rs`, `tn test tests`, nextest, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W81 | v1 follow-up, rev 66: `Symbol = Arc<str>`, `SharedParseCache`/`SharedTypeCache` as `Arc<Mutex<...>>` with poison recovery, the `Project` `Send + Sync` test and the two-thread/shared-cache tests, and the documentation/status synchronization | `cargo test -p analysis --test parallel`, `cargo test --workspace`, `tn test tests`, nextest, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W82 | v1 follow-up, rev 67: `VirtualDocuments` (URI/path maps), the virtual-path assignment for every non-`file:` scheme, the generalized open/change/save/close/focus/publish paths, the remote protocol test, and the documentation/status synchronization | `tools` tests, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W83 | v1 follow-up, rev 68: `emit_abi_manifest` shared by the old pipeline, `tn check --emit-abi` and the build/run path; the analysis path's manifest write/baseline comparison; `crates/driver/tests/f0b.rs::abi_manifest_and_baseline_use_the_analysis_result`; documentation/status synchronization | `cargo test -p driver --test f0b`, `cargo test -p driver --test abi_baseline --test public_abi_manifest`, `tn test tests`, nextest, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W84 | v1 follow-up, rev 69: `print_trusted` and `lint::report_context_uses` shared by both pipelines; `tn check --trusted-report` and `tn lint context` routed through `analysis::Project`; the check/lint trace marker; `crates/driver/tests/f0b.rs::{trusted_report_uses_the_analysis_result, lint_context_uses_the_analysis_result}`; documentation/status synchronization | `cargo test -p driver --test f0b --test lint`, `tn test tests`, nextest, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W85 | v1 follow-up, rev 70: the declaration fingerprint and definition-sequence helpers; the type-cache candidate lookup, parse-cache identity and per-source metadata; the incremental checker seed, `TyCtx::absorb_after`, filtered item checking and the split finish phases; `crates/analysis/tests/cache.rs::{a_body_only_edit_reuses_the_unchanged_modules_type_result, incremental_reuse_covers_the_synthetic_prelude}`; documentation/status synchronization | `cargo test -p analysis --test cache`, `cargo test -p analysis -p ty`, tools session/protocol, `tn test tests`, nextest, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W86 | v1 follow-up, rev 71: `build_analysis::applicable` accepting `--trusted-report`; the analysis path printing `print_trusted` before entry validation/codegen; `crates/driver/tests/f0b.rs::trusted_report_on_build_and_run_uses_the_analysis_result`; documentation/status synchronization | `cargo test -p driver --test f0b`, `tn test tests`, nextest, `cargo clippy`, `cargo fmt --check`, `check_status.py` |
| W87 | v1 follow-up, rev 72: `Stmt::Loc`, statement locations, variables and `-g` at `-O0`; the extension engine delegation | `cargo test`, `npm test`, `check_status.py` |

## 11. Deferred and open items

<a id="P56.11.1"></a>

- F3 landed with rev 3/rev 4 (rename and the six fixes in Sections 5.8 and 5.15), rev 5 added
  `prepareRename` (Section 5.8.7), rev 7 added references and document highlights (Section 5.16),
  rev 8 added signature help (Section 5.17), rev 9 added formatting (Section 5.18), rev 10 added
  workspace symbols (Section 5.19) and rev 11 added method, type-alias and overload rename
  (Section 5.8).
- A method rename follows the connected interface/virtual slot component; by default two unrelated
  same-name interfaces are renamed together when one implementer method fills both. With
  `renameSplitSharedImplementers` the selected interface's side is renamed and the shared implementer
  is duplicated, while a virtual/recursive shared implementer and a selection on the implementer
  itself are refused. A standard-library or dependency slot is refused unless
  `renameOutsideRootPackage` is on; a synthetic stdlib source is still refused. A dynamic interface,
  bound and default call is indexed as an exact use of the contract declaration. An overload-group
  call that selected a member is a `UseKind::OverloadCall` reference to it; a member rename replaces
  it with the new member name only in the member's own source file, and a call in another source is
  reference-only (the group may be exported while the member is private). An alias rename stays in
  its declaring module because aliases are module-local. `prepareRename` shares the same refusals.
- Semantic-token modifiers, range and delta landed in rev 35. The parser records each type-argument
  list's `<...>` span (`TypeSegment.args_span`), the delimiters are operator tokens and a merged
  `>>` is split back into one closing delimiter per segment (rev 43). A delimiter is still the same
  `operator` token kind as a comparison; the distinction is its span, not a separate legend entry.
  Method completion
  after `.` landed in rev 6, module-member completion in rev 13 and the native/type-receiver/attribute
  surface in rev25. Rev81 adds checker-owned specialized receiver/bound/where/access filtering,
  direct-import visibility, instantiated method details, enum methods and structural metadata.
  Constraints requiring future method arguments stay undecided until the call; uninstantiated
  descriptor bodies with no checked Type record have no invented receiver. Associated const-generic
  extension forms rejected by the compiler remain absent. The generic associated-call parser form
  `Box<i32>.method<U>(...)` remains a compiler limitation; completion does not claim to fix it.
- Module-member completion covers a module import/alias or a root module path the compilation
  loaded, including a multi-segment fully-qualified path (`core.cmp.`, or an alias followed by a
  sub-path); a named-declaration import is not a module namespace, a value that shadows the module
  name wins through `type_at`. Only exported declarations are offered. Group imports, alias
  suggestions and auto-import landed in rev 32 (Section 5.14.6/P56.5.14.7).
- References report exact and coarse uses in real source files; a coarse use is reported at its
  enclosing span and the exact record wins when one node has both, so an occurrence is listed once.
  A standard-library declaration is presented as its `typednative-stdlib:/<module>` document (rev 36);
  loaded generated sources use the read-only virtual locations of Section5.28.7, and no textual
  search fills missing semantic records. A use bound through an explicit
  import alias is part of the set even though rename leaves it untouched. Document highlights use the
  same set in the requested file: an assignment target is `Write`, another value/field/storage use is
  `Read`, the declaration and a method/type/variant/const are `Text`. A use passed to a `write`
  parameter is not classified `Write` in v1 (only assignment targets are known to the query), and a
  coarse span covers the enclosing node rather than just the identifier.
- Signature help lists overload candidates and the selected member. Rev33 already adds generic
  substitution, builtin/function-value signatures and per-signature documentation; the older
  declared-only/null/deferred description is superseded. Function-value types still lack declared
  parameter names/documentation when no definition exists.
- Formatting formats the whole buffer and returns one edit for a full-document request; a range
  request returns only the line hunks that intersect the range, with a hunk returned whole. The
  line diff is quadratic; beyond 4,000,000 line-count products the server returns one coarse hunk
  for the changed middle (common prefix/suffix kept), so it always answers an intersecting partial
  range. The defaults of `FormattingOptions` are byte-identical to `tn fmt`;
  `insertSpaces`/`tabSize` adjust the indentation unit, `insertFinalNewline` the final newline and
  `trimFinalNewlines` extra trailing blank lines, while `trimTrailingWhitespace = false` cannot
  restore whitespace the formatter removed and alignment not a multiple of four is left untouched.
  A file the parser rejects is left untouched rather than partially rewritten.
- Pull diagnostics answer a document from the latest completed analysis with the same set the push
  published; the result id is the analysis generation, so `unchanged` is only reported when the client
  carries the current generation. `workspace/diagnostic` is the full scan of P56.5.5.8: every `.tn`
  under the workspace folders, including a clean file with no items, plus the files the analyses
  report outside them. An unknown file in a document pull is an empty `full` report. Push remains
  available; a document pull does not recompute diagnostics, and the workspace scan caches one result
  per generation.
- The call hierarchy resolves a call through the checker's selected target; a builtin, a function
  value and a target with no declaration are omitted because they have no hierarchy item. A
  function/method declaration yields the item even when `def_at` would resolve a synthetic parameter
  (an interface method's `Self`). Since rev 58 one index is built per generation and reused by
  `prepare`, `incoming` and `outgoing`; the index is in memory and a new generation builds exactly
  one new one. No persistent cross-generation call graph is built.
- Workspace symbols rank a case-insensitive fuzzy match - exact, prefix, a word-boundary run or
  camel/snake abbreviation, a substring, then a gap-tolerant subsequence, with ties preferring fewer
  skipped characters, a shorter name and path/position - report only the compilation's real source
  files (a synthetic or generated source is absent). A resolving client receives nested
  `WorkspaceSymbol`s whose range is filled by `workspaceSymbol/resolve` (rev 61); a flat client
  receives `SymbolInformation` with the range already present. An empty query keeps path/position
  order; a query character that is absent or out of order matches nothing.
- Inlay hints cover the inferred `let`/`const` and closure-parameter types, the declared parameter
  name before an explicit call argument, the type of a `for` element/index binding or a
  `match`/`if let`/`while let` pattern binding, the structural-loop handle labels, an explicit
  `[read]`/`[write]`/`[move]` suffix, the target of a recorded implicit numeric widening and the
  common result type of a promoted arithmetic operator. A parameter hint needs a
  checker-selected declaration with recorded parameter names; a self-naming argument, a receiver, an
  extra argument and an unresolvable call contribute nothing. A destructuring `for` pattern is covered
  through its own pattern bindings. A numeric hint exists only where the checker recorded the
  conversion (`CheckResult::numeric_coercions`, every site `expect_coerce_value` accepts: argument,
  annotated binding, return, assignment, field and array element, plus a mixed-width operator); a
  same-type expression and a comparison result stay quiet. The target and result types use the same
  shared nominal-aware text as the other type hints.
- Inlay hints inside a closure body or a block expression are reached through the expression walk;
  a binding/argument outside the requested range is filtered by its hint position.
- Only the E4305 visibility fix edits another file: it inserts `internal ` or `export ` at the
  private declaration named by the compiler's "not exported" note. The direct-import E4305 also has a caller-only defining-module import action (rev81). A
  declaration with no real source (a synthetic/generated source), an extension, an overload group and
  a module-local `type` alias contribute nothing. The other quick fixes stay in the diagnostic's
  file; a rename is still the only multi-file rename-like edit.
- The Test Explorer remains a client-side `TestController`: discovery is lexical over `**/*.tn`
  and the compiler re-validates each selected test. Rev81 adds a hash-validated persistent discovery
  index, continuous Run, retained native Debug and measured executable-line Coverage (Section5.32).
  There is no server test protocol, cached test result or branch-coverage claim; retained directory
  artifacts remain outside the single-file compiler contract. `node:test` covers client logic;
  isolated real Extension Host entries cover language providers, generated navigation, remote
  providers and native test profiles. Native DAP and POSIX runtime evidence are recorded separately;
  ordinary activation alone is not native-debugger or coverage acceptance.
- A diagnostic's `codeDescription` exists only for a code in the `diag::explain` table; the link is a
  `typednative-doc:/diagnostics/<code>` virtual document served by `typednative/explain`, and the same
  table backs `tn explain <CODE>`. A code without an entry has no link; the table is explicit and complete for the audited emitted-code inventory (rev81), with no
  fallback for unknown/reserved codes.
- A full workspace pull scans every `.tn` under the registered folders, analyzing each project's
  current input and then each uncovered file as its own input. It uses the merged overlay of every
  project (rev 54). A package analysis already covers its imported modules; the scan does not
  re-analyze them. It is a pull-time operation (one analysis per project input plus one per
  uncovered file), cached per scan generation; it does not change any project's published
  diagnostics and it does not push diagnostics for the files it discovers. A file excluded by the
  walker's directory list, a file behind a symlink and a file outside every workspace folder is not
  a scan source (a dependency reported by an analysis can still appear in the report).
- A struct pattern is not a checked or lowered construct in v1; F3 does not index its type/field
  names, so a rename leaves them untouched. Implementing struct patterns must add those uses.
- Untitled buffers are virtual projects (Section 5.33, rev 53): the text is the overlay, the package
  is synthetic and a manifest above the virtual path is ignored; the virtual path is never written
  and every result carries the original URI. `workspace/diagnostic` does not scan them, a save keeps
  the buffer and a close discards it. Simultaneous multi-root analysis is delivered in rev 54
  (Section 5.22). Registered remote roots use the snapshot/package-reader mode of Section5.33;
  file/folder/root moves compose through Section5.31.2. Remote text is never materialized locally.
- Hover documentation accepts contiguous `//` comments and `/* ... */` blocks above the declaration;
  attribute lines may be skipped; a blank line, a `//@`/`//~` directive or a code line ends attachment, and a
  position with only a type (no resolved definition) has none. The same nominal-aware type text is
  used by hover, completion details, inlay hints and signature help.
- The analysis switches are available from the command line, `initializationOptions` and
  `workspace/didChangeConfiguration` (rev 37); the VS Code settings are `typednative.analysis.*`.
  `workspace/didChangeWatchedFiles` compares an event's bytes with the project's analyzed source
  cache and reanalyzes only the affected project (rev 57), using the parse/type caches and
  conditional body reuse described below.
- The rename opt-ins (`outsideRootPackage`, `splitSharedImplementers`) are read at `initialize` and
  by `workspace/didChangeConfiguration`; the notification updates every session and the live front
  end (rev 62), so a rename uses the new value without a restart and the refresh keeps the next
  generation coherent.
- A generated namespace recorded by a previous build is regenerated through `import c`, not loaded
  from disk (the F0b limitation, unchanged here).
- `DiagnosticTag.Unnecessary` is emitted for W0302 and `DiagnosticTag.Deprecated` for W3202 (a use of
  a declaration marked `@deprecated`, Phase 32 rev 12); the server builds the tag list from both
  protocol flags, and a diagnostic with neither has no tags.
- A persistent parse/type cache: rev 60 caches the parsed AST per source (name + content hash +
  `partial_moves`) across generations, so an unchanged file is not parsed again. Rev 63 adds the
  compilation type cache: a coherent `FrontendData` keyed by the compilation's source hashes, the
  type-affecting options and a deterministic package hash is reused across generations, skipping
  resolution and the whole-crate type check. A changed module/option/package misses the exact entry;
  rev 70 adds per-module body reuse for a changed source whose declaration fingerprint and resolved
  definition sequence match (D61), while a body edit that moves a crate-global `DefId`, a declaration
  change or a package-structure change falls back to the full check.
- The `.vsix` is packaged per platform: `npm run package` copies the release server for the host
  into `server/<platform>-<arch>/` and `vsce` includes it. A configured `typednative.server.path`
  always wins; the bundled binary is used only for the default. No binary or `.vsix` is committed.
  The archive also carries the extension's production dependencies, because the compiled client
  loads `vscode-languageclient` at run time; `scripts/verify-package.mjs` fails packaging when the
  client, its dependency or the platform server is missing.
- Multi-root workspaces keep one worker/session per folder and analyze every folder concurrently
  (rev 54): a query for an inactive folder is answered from that folder's completed analysis, the
  pushed diagnostics are merged across folders, `workspace/symbol` merges every project's ranked
  symbols, and a folder removal drops its worker and clears its diagnostics. A dependency or
  standalone path outside every folder routes to the active folder (whose front end loaded it), an
  untitled buffer to the default project, and the work-done token is shared (one project reports at
  a time). Simultaneous analyses therefore use one thread and one compiler state per folder; a
  workspace with many huge folders keeps them all resident.
- Rev 28 covers typed expressions (literals, operators, indexes, tuple elements, vector
  components/swizzles, range bounds and call chains), faithful function/range/type-set/pack/vector
  type text, vector/tuple/range members, prelude builtin signatures and descriptions, and the
  semantic-token keyword/name precedence. Rev 32 covers the completion contexts; rev 33 adds
  go-to-definition in the virtual standard library, signature help for builtins, function values and
  generic substitution, `implementation`/`declaration`, type hierarchy, selection ranges and
  document links. Standard-library and loaded generated documents are read-only virtual sources
  under Section5.28.7. Type hierarchy uses dynamic registration; the current `lsp-types` version
  is0.97. Selection ranges are AST spans plus
  the lexical token, not a comment- or literal-aware parser. Document links resolve the filesystem
  candidates and the loaded/standard-library modules, not every include root a `build.tn` could
  declare. A function value's signature has no declared parameter names and no documentation.
  Rev81 adds inner HIR/MIR/item checkpoints, remote package-aware snapshots and file/folder/root
  rename composition. Native aggregate/string, lexical-scope, optimized-source and POSIX/thread
  debugger evidence is recorded in the delivery report; remaining engine limitations and integrated
  acceptance gaps must be reported separately rather than restating those features as absent.
  Rev 53 delivers untitled buffers (Section 5.33); rev 54 delivers simultaneous multi-root analysis
  (Section 5.22); rev 55 coordinates the related files of a project in a pull report (Section
  5.5.9); rev 56 adds the range-limited diagnostic request (Section 5.5.10). Rev 34 delivered
  the problem matchers, JSON schema and status bar; rev 37
  delivered the live settings and incremental sync; rev 38 delivered the diagnostic tag; rev 44
  delivered the progress reporting; rev 48 delivered the Test Explorer (Section 5.32); rev 49
  delivered the diagnostic-code descriptions (Section 5.5.7).

## 12. Specification impact

<a id="P56.12.1"></a>

This phase **adds** the editor contract and **supersedes Phase 29 Ã‚Â§5.2** completely: rev 1 adopted
the diagnostics/hover/goto-definition/rename subset, rev 2 adopts the remaining document-symbol,
semantic-token, inlay-hint and completion features (Phase 29 rev 8), and rev 3 specifies broad rename
and code actions (F3). Phase 29 remains frozen and Deferred for the formatter, test runner,
debugger/profiler, MIR/LLVM optimizations and MLIR evaluation.

Rev 3 additionally revises **Phase 01 rev 25** (the exact member spans F3 edits) and **Phase 02
rev 9** (`UseSite.via_alias` and the exact member uses). Both are additive tooling data: no language
rule, name-resolution rule, code generation rule or compiler diagnostic code changes. Phase 43's
import spans and Phase 32's W3201 are reused unchanged. Rev 7 adds no cross-phase change: it
consumes the Phase 02 `UseSite` index and the Phase 01 `name_span` contract unchanged. Rev 8
likewise adds none: `signature_help` reads the existing `fn_sigs`/`fn_param_defs` tables and the
selected call target. Rev 9 adds none either: `format_source` is the existing parser, lexer trivia
and `pretty` formatter over the buffer text. Rev 10 adds none: `workspace_symbols` projects the
existing document-symbol outline over the compilation's files. Rev 11 adds none either: the type
alias uses are Phase 03 rev 31's `Resolution::type_alias_uses`, overload membership is the existing
`Resolution::overload_groups`, and the member spans are the AST's `OverloadDecl.members`. Rev 12
adds one editor-facing record in `ty`: `method_use_defs` marks the contract/default declaration named
by a dynamic interface, bound or default call, so the use index includes that call site; it changes
no language rule, diagnostic code or lowering. Rev 13 adds none either: module-member completion is a
projection of the existing `ModuleGraph`/`ExportMap` and changes no compiler state. Rev 14 adds no
compiler state: the shared nominal-aware type text and hover documentation are query-layer text over
the existing `Def` spans and tables, and the overload candidates read
`Resolution::overload_groups`. Rev 15 adds no compiler state either: the assignment-target set is
AST data and the coarse/exact projection reads the existing `UseSite` index. The CHANGELOG entries
of 2026-11-21 and 2026-11-22 record the revisions; the Feature Plan and Design remain documents, not
normative sources, except where this phase cites them for implementation guidance.
