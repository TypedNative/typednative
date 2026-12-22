# TypedNative for VS Code

The v1 TypedNative editor client (Phase 56). It starts `typednative-lsp` over stdio
and provides diagnostics, hover, goto-definition, references, document
highlights, signature help, formatting, document and workspace symbols,
semantic tokens, inlay hints, completion, rename (locals, parameters, fields,
types, variants, functions, methods, aliases and imports), quick fixes,
a Test Explorer for `@test` functions and native debugging through `lldb-dap`
or CodeLLDB, with a launch-only fallback when neither is installed.

## Build

Requires VS Code 1.88 or newer.

```bash
cargo build --manifest-path tools/Cargo.toml -p typednative-lsp
cd editors/vscode
npm install
npm run compile
npm test
```

`npm test` compiles the client and runs the `node:test` cases for the Test
Explorer's lexical `@test` discovery, launch paths, grammar structure, and client
synchronization, settings and lifecycle boundaries with a stubbed VS Code API.
It does not start an Extension Host or a native debugger.

On Windows, `npm run test:host` runs the extension inside the installed VS Code
Extension Host, using the debug LSP and compiler binaries built above (also run
`cargo build -p driver` from the repository root). No download or test dependency
is required. Set `VSCODE_EXECUTABLE` if Code is installed elsewhere. Each run
uses a separate profile, extensions directory and fixture workspace under
`target/vscode-host-tests`; it preserves `results.json` and logs there without
changing the user's VS Code settings or extensions. The smoke checks activation,
hover/definition, completion, rename, formatting, diagnostics, untitled documents
and the public restart command. It does not inspect visual styling or run a
native debugger session.

## Debug launch

The extension contributes a `typednative` launch configuration. It builds the
`.tn` program with `tn`, then delegates source breakpoints, stepping, call stacks
and variables to `lldb-dap` (`typednative.debugger.path`, then PATH and the usual
LLVM install directories). If no `lldb-dap` is found, it uses the installed
CodeLLDB extension (`vadimcn.vscode-lldb`). Without either engine it warns and
runs the executable without stopping at breakpoints. Attach is not supported.

```json
{
  "type": "typednative",
  "request": "launch",
  "name": "TypedNative: Launch",
  "program": "${workspaceFolder}/src/main.tn",
  "args": [],
  "noBuild": false,
  "release": false
}
```

Without `noBuild` it runs `tn build` (the `typednative.tn.path` executable) from
the package root found by walking up to `package.tn.json`, or from the source's
directory for a standalone file, and adds `-O2 -g` for `release`. The default
build retains debug information without optimization; release optimization may
move breakpoints and make variables unavailable. The executable is
`<package>/target/debug/<stem>.exe` (`target/release/` with `release`), the
standalone source directory's `<stem>.exe`, or the explicit `executable`.
`args`, `cwd` and `env` apply to the launched program; `stopOnEntry` is available
with a native engine. Relative `program`, `executable` and explicit `cwd` paths
resolve against the configuration's workspace folder (the extension host's
working directory when no folder is supplied), before the build changes its
working directory. The command `TypedNative: Debug Program` starts the same
configuration for the active file.

## Run the Extension Host

```bash
code --extensionDevelopmentPath=editors/vscode
```

Set `typednative.server.path` to the built binary (for example
`tools/target/debug/typednative-lsp.exe`) or add it to `PATH`. The server analyzes
the project input selected from the workspace root (`src/main.tn` or `src/lib.tn`
in a package, or the opened file) and mirrors `tn check`; it never runs code
generation, link or a build action.

## Package

```bash
cd editors/vscode
npm ci
npm run package
```

`npm run package` compiles the client, builds the locked release server with
remapped source paths, copies it to
`server/<platform>-<arch>/`, runs `vsce package` and verifies the archive. The
resulting `.vsix` contains the compiled client, its runtime dependencies
(`vscode-languageclient` and its transitive dependencies) and the server for this
platform; when `typednative.server.path` is left at its default the extension uses
the bundled binary. A package for another platform is built on that platform (or
with `TYPEDNATIVE_LSP` pointing at a matching binary for the packaging host).
Packaging reads the host Cargo source cache and installed production npm
dependencies to assemble `LICENSE.txt`. When supplying a binary, populate the
cache first with `cargo fetch --locked --manifest-path ../../tools/Cargo.toml`
and ensure it matches the tools lockfile. No binary or `.vsix` is committed.

The package is **platform-specific**: it is built with `vsce package --target <platform>-<arch>`
and named `typednative-<platform>-<arch>-<version>.vsix` (`win32-x64`, `win32-arm64`,
`linux-x64`, `linux-arm64`, `darwin-x64`, `darwin-arm64`), so the Marketplace serves each
platform its own bundled server.

### Publishing

Publishing needs a Marketplace publisher and a personal access token, which belong to the
maintainer. Build one package per platform on that platform, then for each:

```powershell
$env:VSCE_PAT = "<token>"
npx vsce publish --packagePath typednative-win32-x64-0.1.0.vsix
```

Before the first publish set a real `publisher` and `repository` in `package.json` (the
repository field is currently a placeholder) and add an icon and a `LICENSE` file. The
Marketplace signs the packages it serves; there is no separate signing step in this repository.

## Rename options

Both are off by default and apply live to the next analysis.

- `typednative.rename.outsideRootPackage` - allow a rename to edit a dependency
  package's real source files. A synthetic/generated source (the standard
  library) is still refused.
- `typednative.rename.splitSharedImplementers` - when renaming an interface
  contract, split a method that also implements an unrelated same-name interface
  by duplicating it, instead of renaming both interfaces together. Selecting the
  shared implementer itself, a virtual implementer or a recursive implementer is
  refused.

Analysis settings (`typednative.analysis.*`) also apply live. Clearing
`targetTriple` or `targetCpu` to `""` restores the defaults; setting
`trustedBudget` to `null` clears the budget (`0` permits no trusted declarations).
Package semantics still apply on top of these defaults.

## Test Explorer

`@test` functions appear in the Test Explorer grouped by file. Discovery is
lexical (the compiler re-validates on run) and accepts `@test`, the optional
`name = "..."` argument and the optional `trusted` modifier. Nested
`@group_attr(...)` wrappers are flattened in source order, so
`@group_attr(@test)` is discovered too. Nested block comments
are skipped and supported string escapes (including `\xNN` and `\u{...}`) are
decoded for exact test filters; the default display
name is `<file-stem>::<function>`, the name `tn test` uses. Running a test
executes one `tn test <file> --filter <display> --exact` process with the
`typednative.tn.path` executable (default `tn`) and shows its output in the
`TypedNative Tests` channel; exit code 0 is pass and any other exit is fail.
The tree refreshes at activation, from
the Test Explorer refresh button, and when `.tn` files are opened, edited,
created or deleted. Discovery is persisted per workspace and reused only when
the saved source hash matches. Unsaved edits update discovery without replacing
the saved index.

The `Run` profile supports continuous execution after saved source or package
metadata changes. Reruns are serialized and changes during a run coalesce into
one following run. Save edited tests and helpers before execution: native tests
execute saved files.

The `Debug` profile builds a retained native test and requires a real native
debugger; it does not use the launch-only fallback. `Executable-line Coverage`
runs LLVM/O0 tests and displays actual covered and uncovered emitted source
lines. This is line coverage, with no branch counts. Editing a covered source
invalidates its displayed coverage. Both profiles operate on saved file sources;
virtual filesystem sources require an execution provider and are refused.

## Commands

- `TypedNative: Restart Language Server`
- `TypedNative: Show Language Server Output`
- `TypedNative: Reanalyze Workspace`

The `Run`/`Run test` code lenses and the `typednative` task type also invoke `tn`
for the active file.

## Scope

The language server mirrors `tn check`: analysis does not link or run programs.
C imports can refresh generated bindings and caches. Workspace folders have
separate analysis sessions. Remote and virtual workspace roots are enumerated
through the client's filesystem provider, including source and package metadata;
sibling imports and unopened sources participate in analysis. Unsaved buffer
text takes precedence over filesystem snapshots. Untitled buffers and non-local
documents outside registered roots remain independent virtual projects.

Standard-library, generated-source and diagnostic-explanation documents are
read-only references. Navigation uses their checked source text; opening them
does not create another analysis project. File/folder rename notifications
update import paths, open buffers and analysis automatically.

Tasks, Run / Run test code lenses, the Test Explorer and debug launches invoke
`tn` or the built executable explicitly; they execute in the extension host's
environment and require paths and tools accessible there.
