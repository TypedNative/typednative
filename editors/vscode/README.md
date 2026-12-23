# TypedNative for VS Code

> **Research use only.** TypedNative is co-developed with AI. Its standard
> library has not undergone an independent external security audit.
> **Do not use it in production.** Open only trusted projects. See the
> [security policy](https://github.com/TypedNative/typednative/blob/main/SECURITY.md).

The TypedNative extension starts `typednative-lsp` over stdio
and provides diagnostics, hover, goto-definition, references, document
highlights, signature help, formatting, document and workspace symbols,
semantic tokens, inlay hints, completion, rename (locals, parameters, fields,
types, variants, functions, methods, aliases and imports), quick fixes,
a Test Explorer for `@test` functions and native debugging through `lldb-dap`
or CodeLLDB, with a launch-only fallback when neither is installed.

## Install a VSIX

The v0.0.2 candidate is local. Once released, use the matching VSIX and
its detached signature from the same [GitHub release](https://github.com/TypedNative/typednative/releases)
as the SDK. Follow the [verification instructions](https://github.com/TypedNative/typednative/blob/main/manual/tutorials/installation.md#verify-the-download)
before installation. The v0.0.1 release predates these VSIX packages.

Use VS Code 1.88 or newer. With the candidate manager, run `tn sdk vscode`
to install the signed VSIX for the globally active SDK. The command looks
for the standard Windows installation or the Linux `code` command on PATH.
Restart VS Code and choose **TypedNative: New Project...**.

For manual installation, choose the package for the machine running the
extension, including in a remote workspace. In the Extensions view choose
**… → Install from VSIX…** or run one command from your download folder.

```sh
# Windows x64
code --install-extension typednative-win32-x64-0.1.0.vsix
# Linux x86-64 with glibc
code --install-extension typednative-linux-x64-0.1.0.vsix
```

Open a `.tn` file and hover over a symbol. Leave `typednative.server.path`
at its default to use the bundled language server. Reset any stale override
if startup fails and check the TypedNative output channel. You only need the
[SDK](https://github.com/TypedNative/typednative/blob/main/manual/tutorials/installation.md)
for compiler tasks such as running programs or tests. The VSIX does not include `tn`.

## Select an SDK

Click the SDK version in the status bar or run **TypedNative: Select SDK Version...**
in a trusted workspace. Choose an installed default or install, update or remove
a version. The active file’s nearest package pin wins over the global default.
A missing version is marked in the status bar and requires explicit installation.
Use `tn sdk list --json` to inspect this choice in a terminal.

At startup or after changing SDKs with the picker, the extension prefers an
explicit server path, then a server supplied by the selected SDK, then its
bundled server. The v0.0.1 SDK has no language server. After changing a pin
on disk, restart the language server to refresh the workspace-wide selection.
See [installer instructions](https://github.com/TypedNative/typednative/blob/main/scripts/phase66/README.md#manage-versions).

## Create a project in VS Code

Open the Command Palette (`Ctrl+Shift+P`) in a trusted window.

1. Run **TypedNative: Check SDK and Toolchain**. The **TypedNative SDK**
   output shows the selected executable, its origin and the diagnostic result.
   Newer compilers use `tn doctor --json`. The original v0.0.1 SDK uses a
   temporary native build without running the program. Missing LLDB only affects debugging.
2. Run **TypedNative: New Project...**. Search by name or description and
   choose a starter. The original v0.0.1 SDK offers **Application** and
   **Library**. SDKs with `tn init --list-templates` also supply runnable
   examples such as **Command line**, **JSON configuration** and **Vector motion**.
3. Enter a lowercase package name, choose a local parent folder and select
   **Open in New Window**. The extension runs `tn init` in a new subfolder.
   Existing folders are never reused. Open `src/main.tn` or `src/lib.tn`.

For a runnable example, open the integrated terminal in the new project,
run `tn run` and then `tn test`. Edit `src/logic.tn` and rerun the test.
If an example is missing, check the active SDK with **TypedNative: Check SDK
and Toolchain**. Updating the extension alone does not update the compiler.

Tasks, Test Explorer, debugging and these commands use `typednative.tn.path`.
The default searches absolute PATH entries first, then the per-user installer
under `%LOCALAPPDATA%\TypedNative\managed\sdk\bin` on Windows or
`~/.local/share/typednative/managed/sdk/bin` on Linux. Set an absolute compiler
path to pin another installation. A stale explicit path takes precedence
until you reset it. If the check fails, verify the native toolchain and
restart VS Code from a developer shell after changing PATH.

## Build from source

Requires VS Code 1.88 or newer.

```bash
cargo build --manifest-path tools/Cargo.toml -p typednative-lsp
cd editors/vscode
npm ci
npm run compile
npm test
```

For SDK integration tests, set `TN_TEST_SDK` to the development compiler and
`TN_TEST_LEGACY_SDK` to the original v0.0.1 executable before running `npm test`.
Use absolute paths. Tests without a supplied SDK skip its integration case.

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
the bundled binary.

Packaging requires Python 3.10+ (`py -3` on Windows, `python3` elsewhere).
The verifier checks archive integrity, platform metadata, required files,
executable format and permissions, and the exact staged server bytes.
A native build also opens a document and requests symbols over stdio.

Set `TN_VSIX_TARGET` to `win32-x64` or `linux-x64` to select an explicit
package. Cross-building needs the corresponding Rust target and linker.
Alternatively supply a matching release binary via `TYPEDNATIVE_LSP` after
`cargo fetch --locked --manifest-path ../../tools/Cargo.toml`. Use the same
lockfile and remapped paths. Packaging collects notices for the selected target.
For a cross-build, transfer the trusted VSIX and `scripts/check-vsix.py` to the
target system and run the smoke test there, for example on Linux:

```sh
python3 -I -B scripts/check-vsix.py typednative-linux-x64-0.1.0.vsix linux-x64 --smoke
```

Keep the generated packages and binaries out of Git.

### Publishing

Publishing needs a Marketplace publisher and a personal access token, which belong to the
maintainer. Build one package per platform on that platform, then for each:

```powershell
$env:VSCE_PAT = "<token>"
npx vsce publish --packagePath typednative-win32-x64-0.1.0.vsix
```

Before publishing, confirm publisher ownership, repository metadata and the icon. The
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

## Inspect a stopped program

Build with the matching SDK and set a breakpoint on the first `println`.
Press F5 and open **Run and Debug → Variables**.

```tn
struct Pair { x: i32, y: i64 }
function main(): void {
    let count = 42;
    let pair = Pair { x: 7, y: 13 };
    let items: [i32; 3] = [11, 22, 33];
    let pairs = [pair, Pair { x: 19, y: 23 }];
    println(count);
    println(pair.x);
    println(items[1]);
    println(pairs[1].y);
}
```

Expand `pair` to see `x` and `y`, and `items` to inspect the three fixed
elements. With CodeLLDB, expand `pairs → [1] → y` to read `23`. This uses
the owned array metadata emitted by the updated compiler. Rebuild old
executables and their symbols before testing. Use source breakpoints on
executable statements after initialization. Optimized builds can omit locals.

Turn on VS Code's `debug.inlineValues` to see up to four locals at the stopped
line, with up to three fields or elements per preview. The preview uses scope
and variable requests without evaluating expressions.

`typednative.debugger.arrayFormatter` defaults to `auto`. CodeLLDB loads the
bundled LLDB Python formatter. For a Python-enabled `lldb-dap` set it to `on`.
Set it to `off` for raw fields. The formatter keeps `ptr` and `len` visible
and exposes up to 256 indexed children per owned array. This formatter targets
owned array literals, not the separate `alloc.array.Array<T>` container.

For the native integration test, set `TN_VSCODE_HOST_ENTRY=native.js` and
`TN_CODELLDB` to the extracted, trusted CodeLLDB extension directory. Run
`npm run test:host` with the same compiler and server setup as the other
Extension Host tests. The test requires a real breakpoint and reads the
values through the Debug Adapter Protocol.

## Refactoring and shared compiler settings

Use **Refactor...** on an inferred local name in `let count = 42;` to add
`: i32`. On a decimal or hexadecimal integer, switch bases without changing
the value. Select the exact token or place the cursor inside it. Type insertion
is limited to simple scalar bindings. Comments, strings and typed declarations
do not receive an inferred type edit.

Settings under `typednative.analysis` apply to the language server and new
check, build, run, lint, explain, debug and Test Explorer invocations. For
example, turn on `typednative.analysis.noGc` to check and build without GC.
Task arguments follow shared flags. Formatting, SDK checks, program arguments
and commands typed directly into a terminal are independent.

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
