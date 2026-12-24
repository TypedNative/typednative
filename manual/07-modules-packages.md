# 07 — Modules, packages and tooling

Use this chapter to split a program into modules, declare local dependencies, configure builds, and choose a test runner. For a guided introduction, see [Modules](tutorials/modules.md) and [the modules example](examples/modules/main.tn). C imports are covered in [11 — FFI](11-ffi.md); optimization controls are in [12 — Optimizations](12-optimizations.md).

Authority: [Phase 43](../docs/plans/phase-43-modules-imports.md) (modules), [Phase 44](../docs/plans/phase-44-build-packages.md) (packages/builds), and [Phase 48](../docs/plans/phase-48-generic-methods-extensions.md) (extensions). Modules are Done with recorded deferrals; packages remain Partial. Later revision rules take precedence over historical status prose inside a specification.

## 7.1 Modules are files

A source file is a module; directories group modules. There is no `mod` declaration or module block. A file stem must be a valid module name: letters, digits and `_`, without a leading digit. A name such as `my-app.tn` produces `E4312`.

```tn
// geometry.tn
export struct Rect { w: i32, h: i32 }
export function area(read r: Rect): i32 { return r.w * r.h; }
```

```tn
// main.tn
import geometry;
import geometry.Rect;

function main(): void {
    let r = Rect(3, 4);
    print(geometry.area(r));
}
```

Imports resolve under the compilation's logical module root. For a single file this is its root directory; package/build namespace roots can change where names are found. Importing a module does not run arbitrary initialization. Top-level `let` declares a global; ordinary statements belong in a function. The simple executable entry is `function main(): void` in the root file; hosted programs can receive the recognized context parameters described in [Phase 51](../docs/plans/phase-51-os-filesystem-process-library.md).

Evidence: [sibling import](../tests/modules/import_sibling.tn), [top-level statement rejection](../tests/modules/top_level_statement.tn).

## 7.2 Imports

```tn
import a.b.c;              // module binding c; use c.name
import a.b.c.Name;         // one declaration, used as Name
import a.b.c.Name as N;    // local alias
import a.b.{X, Y as Z};    // one import per listed name
export import a.b.Name;   // publish one exported declaration under its own name
```

| Rule | Consequence |
|---|---|
| Paths are rooted module names | `a.b.c` searches for `a/b/c.tn` under the logical root; a missing module is `E4301` |
| Visibility is not transitive | Importing a module does not automatically publish its imports |
| One-name re-export | `export import a.b.Name;` preserves the original declaration's identity and can be chained |
| Re-export restrictions | Aliases, groups, whole modules and generated C namespaces cannot be re-exported (`E4306`); an `internal` declaration gives `E4416` |
| No wildcard or relative import | `a.*` is `E4315`; `..x` is `E4316` |
| Reserved roots | `core`, `alloc`, `std` belong to the library (`E4313`) |
| Duplicate local bindings | A repeated binding is `E4304`; conflicting aliases can produce `E4309` |

Group imports are nonempty and do not nest. An alias changes the local binding, not the declaration's identity. C headers use a separate form, `import c "header.h" as ns;`, documented in [11.5](11-ffi.md#115-c-headers-and-link-inputs).

Evidence: [re-exports](../tests/modules/re_export/), [chained re-export](../tests/modules/re_export_chain/), [wildcard rejection](../tests/modules/wildcard_import_e4315.tn).

## 7.3 Visibility

| Modifier | Scope |
|---|---|
| None | Declaring module |
| `internal` | Declaring package |
| `export` | Importers, including other packages |

`internal` does not replace an import. Package membership follows package identity, not directory proximity. Another package using an `internal` declaration receives `E4416`; an importer using a module-private name receives `E4305`.

An exported signature cannot expose a module-private type (`E4307`) or a package-internal declaration (`E4417`). This also applies to exported extension surfaces. `internal export`, `export internal`, and `internal import` are invalid (`E4431`). Source `export` controls source visibility; foreign linker symbols are a separate matter ([11.2](11-ffi.md#112-declarations-symbols-and-visibility)).

Evidence: [private module](../tests/modules/not_exported/), [cross-package internal access](../tests/packages/internal_cross/), [extension signature leak](../tests/modules/export_leak_extension.tn).

## 7.4 Extensions and imports

An extension pack adds methods without changing the receiver's declaration.

```tn
// In the module that declares Rect:
export extension RectMethods for Rect {
    function perimeter(read self): i32 { return 2 * (self.w + self.h); }
}
```

A pack declared in the receiver type's own module becomes active when the importer reaches that defining module, including by importing the type's name. A pack declared elsewhere requires an explicit import of the pack by name. Importing only a foreign receiver's module does not activate unrelated packs.

```tn
import geometry.Rect;
import decorations.RectLabels;  // opt in to this foreign pack
```

Activation is not transitive. If a type is re-exported, import the re-exported **name** to reach the defining module; importing only the re-exporting module does not activate its original packs. `Result.map_error` is always active. A missing pack gives `E4806`; competing active methods give `E4805` and require explicit qualification.

Evidence: [own-module pack](../tests/modules/same_module_pack_module_import.tn), [foreign pack inactive](../tests/modules/named_ext_containing_module_inactive.tn), [re-export name activation](../tests/modules/re_export_pack_name.tn), [ambiguous packs](../tests/modules/same_module_pack_ambiguous_e4805.tn).

## 7.5 Packages and dependencies

A package has a `package.tn.json` manifest. Dependencies are local paths; there is no registry resolver in the current contract.

```json
{
  "name": "app",
  "version": "0.2.0",
  "dependencies": {
    "lib": { "path": "../lib", "version": "^0.1.0" }
  }
}
```

| Field or file | Purpose |
|---|---|
| `name`, `version` | Package identity and version |
| `dependencies` | Target dependencies |
| `devDependencies` | Test dependencies |
| `buildDependencies` | Build-graph dependencies; not target imports (`E4427`) |
| `private: true`, `workspaces` | Workspace root and member paths/globs |
| `semantics.no_gc` | Boolean selecting the no-GC semantics; not an allocator type name |
| `tests` | Native runner configuration: `root_dir`, `timeout`, `max_threads`, `test_mode` |
| `tn.lock` | Resolved dependency graph |

`--locked` requires a matching lockfile; `--write-lock` writes or refreshes it on `build`/`run`. Graph cycles, version conflicts and invalid manifests are diagnosed. Without `build.tn`, default targets follow the `src/` conventions, including `src/main.tn` for an executable. `tn init` creates a minimal package without a build script or lockfile:

```powershell
tn init --name app app
tn init --lib --name geometry geometry
# From app/:
tn run src/main.tn
```

### Project shortcuts after v0.0.1

With a development build, try this from a fresh directory.

```sh
tn init hello
cd hello
tn check
tn run
tn test
tn build --release
```

Expect `Hello, TypedNative` and one passing test. The default starter includes
`tests/main_test.tn` and sets `tests.root_dir` to `tests`. It preserves existing
README.md and .gitignore files. Use `tn init --minimal hello` for the original
manifest and required sources only. Library starters test the exported `add` function.

Run `tn init --list-templates` to list the [built-in templates](projects/index.md).
Each line contains the ID, title and description separated by tabs.
`tn init --template lib` is equivalent to `tn init --lib`. Select one template
per invocation. `--name` still overrides the directory name.

From any subdirectory, `tn check`, `tn build`, `tn fmt` and `tn lint` use
`src/main.tn` or, if absent, `src/lib.tn` in the nearest package. Formatting
and linting operate on the entry file only. The default lint is `trusted`.
`tn run` requires a main file. For custom layouts, pass the source path
explicitly. `--release` is equivalent to `-O2`. Bare `tn test` runs package
tests, falling back to the tests directory for directive suites.
Outside a package, pass a source file or use `tn test` for the local tests directory.
The released v0.0.1 SDK still needs explicit file paths.

Evidence: [default executable](../tests/packages/default_exec/), [dependency chain](../tests/packages/chain/), [workspace](../tests/packages/workspace/). Implementation: [package crate](../crates/pkg/), [CLI](../crates/driver/src/cli.rs).

## 7.6 `build.tn`

An optional package-root `build.tn` declares a build graph through a restricted static builder. It replaces the default target convention; it is not an arbitrary program compiled and run on the host.

```tn
import std.build;

export function build(write b: build.Context): void {
    let app = b.executable("app", b.source("src/main.tn"));
}
```

| Surface | Current behavior |
|---|---|
| Targets and namespaces | Executable/library targets, dependency namespaces and confined namespace paths |
| Declared actions | Inputs/outputs form a dependency graph; system-tool actions execute during `build`/`run` and use a validated local cache |
| `tn check` | Executes no build action; integrated C translation may still write its restricted `.tn-generated/` output |
| C artifacts | `b.c` objects/static/shared/system libraries and C hosts; `link_c_*` connects declared link inputs |
| Tests | `b.test` and `b.test_suite` declare file-test targets/suites |
| Dependency actions | Disabled by default (`E4434`); `--allow-dependency-actions` explicitly permits them |
| Hermetic actions | `--require-hermetic` rejects non-hermetic actions (`E4428`) |
| ABI baseline | `target.abi_baseline("api.tnabi")` checks a library's public contract on build |
| Resource scopes | `target.scope_path("assets", "assets")` declares a named package directory on an executable or test target |
| Directory installation | `target.install_dir("dist")` installs an executable and its declared scope directories on `tn build` only |

The evaluator supports the documented builder subset, including its bounded conditional forms; it does not execute arbitrary loops, closures or user functions. HOST compilation and invoking a build-dependency tool remain deferred (`E4410`). Read the [current Phase 44 rules](../docs/plans/phase-44-build-packages.md) and [builder implementation](../crates/build/src/buildtn.rs) before extending a script.

The former `build generator` declaration is retired and rejected with `E5508`. Write declarations directly or use the supported item-level `when` / `for type` mechanisms. An old `build input ... = items_with_attribute(...)` example is not a replacement build-script recipe. See [Phase 55 §2.4](../docs/plans/phase-55-structural-reflection.md).

Inspect a graph with `--emit-build-graph` and namespace roots with `--emit-namespace-roots`. Build behavior is exercised by [buildgraph tests](../crates/driver/tests/buildgraph.rs), [package/C-artifact tests](../crates/driver/tests/packages.rs) and [C import tests](../crates/driver/tests/c_import.rs).

For resources beside an installed executable, extend the builder declaration:

```tn
import std.build;

export function build(write b: build.Context): void {
    let app = b.executable("app", b.source("src/main.tn"));
    app.scope_path("assets", "assets");
    app.install_dir("dist");
}
```

Both scope arguments are string literals. Names are case-sensitive, nonempty, contain no whitespace or path separators, and are unique per target; `project` is reserved (`E4440`). Paths are normalized package-relative directories: escaping the package, including through a link, is `E4414`; a missing directory is `E4435`, and a file is `E4436`. Scopes apply to executable/test targets; libraries and C artifacts are rejected with `E4432`. Every executable/test also has the implicit scope `project`, with path `.`.

Scopes name paths and grant no authority. With a supplied `std.fs.FileSystemAuthority`, `open_scope("assets")` returns a confined directory; `open_project_root()` opens `project`. The resource base is nonempty `TN_PACKAGE_ROOT` first (`tn run` and `tn test` supply the package root), otherwise the directory containing the running executable. The fallback uses the OS executable location, not `argv[0]` or the working directory. Thus installed `project` means the executable directory. An unavailable base, missing directory or dynamic unknown name returns `OsError.NotFound`; an undeclared string-literal name is the configuration diagnostic `E4441`. The Windows/Linux provider and authority limits are detailed in [9.5](09-stdlib.md#95-std-the-hosted-layer).

The ordered scope names/normalized paths enter compilation identity and the program cache key; directory contents do not. A build action reading a resource must still declare its input with `b.input_file`. Changing a resource file alone does not recompile the program. Graph dumps print declared scopes in call order; the implicit `project` is omitted.

`install_dir` takes one literal package-relative path on an executable only; a repeated call, test/library target or C artifact is `E4432`, and a path escape is `E4414`. The destination cannot equal, contain or lie inside any declared scope directory (`E4442`); declaring a scope at `.` therefore prevents installation. After a successful `tn build`, installation replaces the executable under its output filename (honoring `-o`) and replaces each declared scope directory at `<install>/<relative>`. Duplicate directory paths copy once; only regular files/directories are copied, links are skipped, and implicit `project` is not copied. Create/remove/copy failures report `E4443`. `tn check` and `tn run` install nothing. The destination is excluded from compilation identity/cache keys, and a program cache hit still installs the current resources. This is a directory layout, without archives, signing or automatic shared-library dependency copying.

Contracts: [Phase 44 §§26–27](../docs/plans/phase-44-build-packages.md#P44.26.1) (rev 37) and [Phase 51 §2.21](../docs/plans/phase-51-os-filesystem-process-library.md#P51.2.21.u1) (rev 35). Implementation: [builder](../crates/build/src/buildtn.rs), [graph validation](../crates/build/src/buildgraph.rs), [installation](../crates/driver/src/install.rs), [scope lookup](../crates/resolve/src/stdlib.rs) and [literal-name validation](../crates/analysis/src/scope_names.rs). [Scope/install fixtures](../crates/driver/tests/scope_path.rs) are repository evidence, not a fresh merged-tree test result.

## 7.7 The `tn` command

```powershell
tn check app.tn
tn build app.tn -O2 -o app.exe
tn run app.tn
tn build --shared library.tn -o library.dll
tn fmt app.tn --write
tn test tests
tn lint trusted app.tn
tn lint context app.tn
tn explain E0301
tn explain --list
```

| Option group | Options |
|---|---|
| Memory semantics | `--strict-memory`, `--no-gc`, `--partial-moves` |
| Trust audit | `--trusted-report`, `--deny-trusted`, `--trusted-budget N` |
| Diagnostics | `--json`, `--deny-unknown-attrs` |
| Target/code generation | `--backend llvm`, `-O0`/`-O1`/`-O2`, `--target-triple`, `--target-cpu`, `--target-feature` |
| Package reproducibility | `--locked`, `--write-lock`, `--require-hermetic` |
| Foreign integration | `--link PATH`, `--c-include DIR`, `--c-define NAME=VALUE`; [FFI commands](11-ffi.md#115-c-headers-and-link-inputs) |
| Public ABI | `--emit-abi`, `--abi-baseline PATH`, `tn abi dump`, `tn abi diff` |

The default backend is LLVM and the default optimization level is `-O0`. Native linking uses clang. The C backend is frozen; current features need not be available there. Inspection options include `--emit-tokens`, `--emit-ast`, `--emit-hir`, `--emit-mir`, `--emit-llvm`, `--emit-alias`, `--emit-loops`, `--emit-resolution`, `--explain-memory` and `--explain-parallel`. Use one inspection purpose per command; generated IR is an inspection surface, not a stable source API.

The authoritative argument grammar is [cli.rs](../crates/driver/src/cli.rs); standalone `translate-c`, `gen-c-header`, `abi` and `init` have their own grammars. Diagnostics identify file/line/column, severity and code; `tn explain` provides available explanations.

### Incremental compilation cache

The compiler budgets **5 GB (5,000,000,000 bytes) per cache directory** by default. Set `TN_INCR_MAX_BYTES` to an unsigned decimal number of bytes before launching `tn` or starting the daemon. For example, this PowerShell session uses a 1 GB budget.

```powershell
$env:TN_INCR_MAX_BYTES = "1000000000"
tn build app.tn -o app.exe
```

An unset or invalid value uses the default. Zero disables reuse and evicts managed entries when the compiler saves its session. Use a separate `TN_INCR_DIR` for a cold build if you want to keep existing entries.

The budget covers program receipts, output hashes, native code generation objects and `session.json` in `target/tn_incr` or the directory selected by `TN_INCR_DIR`. The compiler evicts the least recently used entries first. A program receipt and its output hash are evicted together. Identical native objects share storage through hard links where available. Unchanged payloads keep their modification times. Access times may change on hits.

The limit applies to managed file contents. It excludes filesystem overhead, temporary staging files, build actions under `actions/`, the separate runtime cache, Cargo outputs and final binaries. Cache operations are best effort. File locks or permission errors can delay eviction. Set `TN_INCR_LOG=1` to inspect cache hits and misses.

### Inspecting and cleaning the cache

Run these commands in the package or workspace that owns the build. They honor `TN_INCR_DIR` first, then `TN_TARGET_DIR` and the normal package target directory.

```powershell
tn cache stats
tn cache clean --dry-run
tn cache clean
```

`stats` reports the directory, managed entries and files, native objects, budget and byte counts. Logical bytes count every managed filename. Stored bytes count shared native objects once and use compressed sizes when available. A compiler receipt and its executable hash form one entry. The byte counts exclude filesystem metadata, allocation rounding and files held open by active builds.

`clean --dry-run` previews the managed files without creating the cache or removing anything. `clean` removes those entries under the writer lock. The directory and lock file can remain. The command leaves unrelated files, action and runtime caches, Cargo artifacts and published executables in place. A later build will regenerate missing entries.

On Windows volumes with transparent compression, the compiler enables compression on a fresh intermediate directory for LLVM modules of at least 64 KiB. This covers temporary IR and partitioned native objects. Objects linked into the cache retain their compression. The compiler does not rewrite old objects to compress them. Final binaries, symbol files and import libraries stay outside this directory. Set `TN_INCR_COMPRESSION=0` before starting the compiler to skip the compression request. Other systems and unsupported volumes use normal filesystem storage.

## 7.8 Writing tests

There are two test surfaces. Directive-driven file tests compile fixtures with expected outcomes; native `@test` functions test an application or library inside a generated harness.

Ordinary checks and builds skip native test bodies. Use
`tn check --keep-native-tests app.tn` to catch errors inside `@test`
functions without running them. The same flag works with `tn build`
and `tn run`. Use `tn test` to execute the tests.

```tn
//@ compile-fail
//~ ERROR E0801
function take(move s: string): void { print(s); }
function main(): void { let s = "hi"; take(s); print(s); }
```

File tests use `//@ run-pass`, `//@ compile-fail`, `//@ runtime-fail`, expected diagnostics (`//~ ERROR`, `WARN`, `NOTE`), `.expected` stdout sidecars, and optional `//@ compile-flags:` / `//@ run-env:`. A `//@ check-only: reason` fixture deliberately does not prove linking or runtime behavior. Select file fixtures by path.

```tn
import core.testing;

@test
function addition(): void {
    testing.assert_eq(2 + 2, 4);
}
```

`tn test file.tn` runs native tests in that file; `tn test package_dir` discovers package modules and builds one harness binary, running one process per test. `--list`, `--filter TEXT`, `--exact`, `--skip TEXT`, `--no-run`, `--no-capture`, `--test-jobs N` and `--test-timeout S` configure native tests. They do not turn a corpus file test into a native test. The default per-test limit is 60 seconds from the start marker, with a separate startup limit. Recognized `ProcessContext` / `TestEnv` parameters receive harness-provided values; scratch/package directories are confined capabilities.

Package `tests.root_dir` changes discovery without moving the package's module root. Native harness C link-input integration and the final zero-test policy remain recorded deferrals. See [Phase 44 §25](../docs/plans/phase-44-build-packages.md), [native runner tests](../crates/driver/tests/native_tests.rs), and [the test runner](../crates/driver/src/native_tests.rs). Manual example validation is maintained separately in [verify.ps1](BUILDING.md#test-the-programs).

## 7.9 Diagnostic map

| Situation | Code |
|---|---|
| Module missing / invalid stem / reserved root | `E4301` / `E4312` / `E4313` |
| Duplicate binding / conflicting alias | `E4304` / `E4309` |
| Private declaration / invalid re-export | `E4305` / `E4306` |
| Exported API leaks private/internal declarations | `E4307` / `E4417` |
| Wildcard / relative import | `E4315` / `E4316` |
| Cross-package `internal` / conflicting visibility | `E4416` / `E4431` |
| Inactive / ambiguous extension | `E4806` / `E4805` |
| Invalid manifest / lockfile mismatch | `E4401` family / `E4408`, `E4409` |
| Invoked build-dependency tool / target import in build graph | `E4410` / `E4411` |
| Build-only dependency used by target | `E4427` |
| Action failure / dependency action not permitted | `E4433` / `E4434` |
| Invalid/reserved/duplicate scope name / undeclared literal scope | `E4440` / `E4441` |
| Install directory overlaps a declared scope / installation copy failure | `E4442` / `E4443` |
| Retired `build generator` | `E5508` |

Use [Phase 43](../docs/plans/phase-43-modules-imports.md) and [Phase 44](../docs/plans/phase-44-build-packages.md) for each diagnostic's precise conditions.
