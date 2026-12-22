# C interop in `build.tn` - design (draft)

> **Status:** Design, 2026-11-14, revision 2. **Not normative; adopted by the owner on 2026-11-14.**
> The decisions of §3 were **specified** (not implemented) in three spec changes recorded in
> [`docs/plans/CHANGELOG.md`](../plans/CHANGELOG.md): target facts and the static `if` (Phase 03
> rev 34 §5.12, Phase 33 rev 3 §13, Phase 42 rev 24 §14, Phase 55 rev 18); C libraries in `build.tn`
> (Phase 44 rev 21 §20, Phase 49 rev 21 §7.9); tests in `build.tn` (Phase 44 rev 22 §21). Where this
> note and a phase differ, the phase wins. Codes assigned: **E4435**, **E4436**, **E4437**, **E4438**,
> **W4435**, **W4436** (Phase 44 §7). Not yet registered in [`README.md`](README.md): that file has
> uncommitted edits by its owner, so the registration is left to the commit that adopts this note.
>
> **Evidence:** every "measured" claim below comes from
> the local report `reports/Integração C com tn sem atrito.md`
> and its four notes under `research_notes/Integração C com tn sem atrito/`. The measurements were
> taken on one Windows host with clang and `lld-link`; Linux, macOS and MSVC are **not** measured.
>
> **Owner direction (2026-11-14, in conversation):** C interop is configured **only** in `build.tn`;
> no per-file directives (`//@ c-source:` is rejected); every element has an explicit name that states
> its responsibility; all C operations sit under one parent; a whole directory of C files can be
> linked; paths are package-relative; per-OS configuration comes from target facts and a plain `if`
> evaluated at compile time, not from a closed list of operating systems.

## 1. Scope, non-goals, terminology

**Scope.** How a package declares the C code it uses, how that C code is compiled and linked into
TypedNative programs and tests, how `import c "x.h"` finds its header, and how a test runs
against C, in both directions (TypedNative calls C; C calls a TypedNative library).

**Non-goals.**

- Embedding a C compiler in `tn`. The toolchain stays external (clang), as the link step already
  requires.
- A package manager for native libraries (`pkg-config`, vcpkg). `system_library` names a library
  the platform linker already finds.
- C++ (the Phase 49 C frontend already rejects it).
- Changing the Public ABI or the `extern(C)` rules (Phases 49 and 53).
- Executing arbitrary build logic in `build.tn`; the evaluator stays restricted (Phase 44 §16).

**Terminology.**

| Term | Meaning |
|---|---|
| C library | a named product compiled from C sources by the C toolchain |
| source set | the `.c` files a library compiles, after expansion of its files, directories and trees |
| export header | a header a library offers to importers; `import c "name.h"` resolves against these |
| target facts | compile-time constants describing the platform being compiled **for**: `target.os`, `target.arch`, `target.abi`, `target.pointer_bits`, `target.endian` |
| host | the machine running `tn`; distinct from the target when cross-compiling |

## 2. Measured baseline

What already works (all *measured*, Windows, clang):

- `tn run main.tn --link mylib.c` compiles, links and runs the C file; `--link mylib.o` also works
  (`Target::link`, Phase 53 rev 34). The cache key hashes the linked file by content.
- `tn build --shared lib.tn` leaves `lib.dll` and `lib.lib`; `clang main.c lib.lib` links a C host
  against it.
- A `build.tn` action with `b.system_tool("clang")` produces an object file.

What does not work, and is the reason for this design:

| # | Gap | Evidence |
|---|---|---|
| G1 | No path from an action's output to the link: `Target::link` is filled only from the command line | `cli.rs:391-399`, `pipeline.rs:210` |
| G2 | The package manifest and `build.tn` have no way to name C sources or native libraries | Phase 44 §16-§17 |
| G3 | `import c` only translates the header; it never compiles or links the `.c` | Phase 49 §7, `c_import.rs` |
| G4 | The program cache ignores headers included privately by a `.c` passed to `--link` | measured: editing `priv.h` kept the old output |
| G5 | A C syntax error surfaces as `E0803 clang failed to compile the generated LLVM IR`, with runtime noise | measured |
| G6 | There is no test target in `build.tn`; `tn test` only checks, execution lives in a serial Rust sidecar test (about 11 minutes) | Phase 44 §16 "Deferred"; `codegen.rs` |
| G7 | `tn gen-c-header` selects 0 declarations for an `extern(public)` library, so a C host cannot include a generated header | measured |
| G8 | A system header such as `stdlib.h` does not import (E4923, E4922, E4921) | measured |
| G9 | `import c` requires a package manifest; a single file gives E4301 | measured |

Source conflict to correct in the spec: Phase 49 L12 says there is no extra-object option, but
`--link` exists since Phase 53 rev 34.

## 3. Decisions

Status values follow [`AUTHORING.md`](AUTHORING.md): **Proposed** here means "recommended, awaiting
the owner"; an item the owner already stated is marked **Owner**.

| ID | Decision | Status |
|---|---|---|
| D1 | C interop is declared **only** in `build.tn` (and the source's own `import c`). No per-file directive configures C. | Owner |
| D2 | All C builder operations live under one parent value, `b.c`, of type `build.CToolchain`. | Owner |
| D3 | The parent is named `c` (the language/ABI), not `clang` (the tool). It matches `import c "x.h"`, whose `c` is the provider kind (Phase 49 §7.1). | Proposed |
| D4 | The kind of artifact is explicit in the operation name: `static_library`, `shared_library`, `object_set`, `executable`, `prebuilt_static_library`, `prebuilt_shared_library`, `system_library`. | Owner (intent), names Proposed |
| D5 | Operations are **nouns that declare**, not verbs that build (`static_library`, not `build_static`). `build.tn` never builds at the call; the evaluator only constructs graph nodes (Phase 44 §16), and `build` is already a contextual word (`build input`, `build.Context`). | Proposed |
| D6 | The kind appears again on the link side: `link_c_static(lib)` / `link_c_shared(lib)`. Passing the wrong kind is a type error, not a linker error. | Proposed |
| D7 | Sources are added with `add_source_file`, `add_source_dir` (the directory's `.c` files, not recursive) and `add_source_tree` (recursive); `exclude_source` removes one. No boolean "recursive" flag. | Owner (directory support), names Proposed |
| D8 | All paths are **package-relative** (the directory holding `build.tn`), like `b.source` and `b.input_file`. Leaving the package root is E4414. | Owner |
| D9 | Directory expansion happens in the stage that freezes the graph, not in the evaluator. The evaluator never reads the file system (Phase 44 §16 is kept). | Proposed |
| D10 | Per-OS configuration uses **target facts and a plain `if`**, evaluated at compile time. No `for_os`, no closed OS list. | Owner |
| D11 | The `if` has the same semantics in `build.tn` and in ordinary source: when the condition folds, both arms are type-checked and only the selected arm is lowered. | Proposed |
| D12 | `when` keeps its role (selecting declarations, or an arm that must not be checked); it is not used for build configuration. | Owner |
| D13 | C is compiled by lowering a library into per-file actions of the existing `ActionGraph`; no new execution engine. | Proposed |
| D14 | Tests are declared in `build.tn` (`b.test`, `b.test_suite`); the corpus runner honors a fixture directory with its own `build.tn`. | Proposed |
| D15 | Executing C happens at `tn build`/`tn run`/`tn test`; `tn check` compiles no C. | Proposed (follows Phase 44 §17) |

## 4. Builder surface (proposed spelling)

Spellings are provisional, as everything in the `build.tn` API is (Phase 44 risk table: freeze the
semantics, not the names). What is proposed for freezing is the **grouping, the explicit kind and
the declarative nature**.

| Operation | Responsibility | Result type |
|---|---|---|
| `b.c.static_library(name)` | declare a C static library | `build.CStaticLibrary` |
| `b.c.shared_library(name)` | declare a C shared library | `build.CSharedLibrary` |
| `b.c.object_set(name)` | compile C files to objects, without archiving | `build.CObjectSet` |
| `b.c.executable(name)` | a C program (the host that calls a TypedNative library) | `build.CExecutable` |
| `b.c.prebuilt_static_library(path)` | an already built static library | `build.CStaticLibrary` |
| `b.c.prebuilt_shared_library(path)` | an already built shared library | `build.CSharedLibrary` |
| `b.c.system_library(name)` | a library the platform linker finds (`m`, `ws2_32`) | `build.CSystemLibrary` |
| `lib.add_source_file(path)` | one `.c` file | |
| `lib.add_source_dir(path)` | the `.c` files directly in a directory | |
| `lib.add_source_tree(path)` | the `.c` files in a directory and its subdirectories | |
| `lib.exclude_source(path)` | remove one file from the expansion | |
| `lib.add_include_dir(path)` | a header search directory (`-I`) | |
| `lib.add_define(name, value)` | a preprocessor definition | |
| `lib.require_standard("c11")` | the C standard to compile with | |
| `lib.export_header(path)` | a header importers may use with `import c` | `build.CHeader` |
| `target.link_c_static(lib)` | link a static library into an executable, library or test | |
| `target.link_c_shared(lib)` | link a shared library | |
| `target.link_c_system(lib)` | link a system library | |
| `exe.link_typednative_library(target)` | give a C executable a TypedNative library (uses the `.lib` import library on Windows); required: a `b.c.executable` that never receives it is E4432 (Phase 44 rev 23) | |
| `b.test(name, root)` | a test target | `build.Target` |
| `b.test_suite(name, directory)` | every test file of a directory as one suite with shared configuration | `build.TestSuite` |

`add_include_dir`, `add_define` and `require_standard` apply to the library they are called on.
`link_c_*` applies to any target (executable, library, test, test suite).

## 5. Semantics

### 5.1 Paths and expansion

1. A path is package-relative and may not leave the package root (E4414, as today).
2. `add_source_dir` and `add_source_tree` match files with extension `.c` only. Headers and every
   other file are ignored.
3. The expansion order is the normalized path compared byte by byte, case-insensitively on a
   case-insensitive file system. It never depends on directory enumeration order.
4. `target/` and `.tn-generated/` are never expanded.
5. A symbolic link that resolves outside the package root is rejected.
6. `exclude_source` removes an exact expanded path; excluding a path that was never added is a
   diagnostic (the code is open, §8).

### 5.2 Where expansion happens

The restricted evaluator never reads the file system (Phase 44 §16). Therefore the evaluator only
**records** `add_source_dir("c")`. The stage that freezes the graph, which already reads the package
tree to discover modules, expands it into the file list. The expanded list is part of each action's
`ActionKey` and is printed by `--emit-build-graph`. This also provides the `b.input_dir` that §16
lists as deferred.

### 5.3 Lowering to actions (D13)

A library lowers to one compile action per source file, then one archive action (static) or one
link action (shared):

- compile: `clang -c -MD -MF <depfile> -std=<standard> -I... -D... <file> -o <object>`;
- archive: the toolchain's archiver over the objects in the expanded order;
- the depfile records every header actually included; those headers become observed inputs of the
  compile action, the mechanism `import c` already uses for its transitive includes. This closes G4.

One action per file gives incremental rebuilds: editing one `.c` recompiles that object and re-runs
the archive step. The target triple, the compiler identity and the standard are in the key.

### 5.4 Linking (closes G1)

The frozen `BuildGraph` gains a list of **link inputs** per target (objects, archives, shared
libraries, system libraries), filled by `link_c_*`. The pipeline fills `Target::link` from that list
instead of only from the command line. The program cache key already hashes linked files by
content; it additionally covers the library's `ActionKey`, so a change in any C source or included
header invalidates the program. `--link` on the command line keeps working and is appended.

### 5.5 `import c` header resolution (closes G3, in part)

`import c "mylib.h" as clib;` keeps its grammar and its stage (Phase 49 §7). The only change is
where the header is found: the include directories and export headers of the C libraries linked to
the **importing target** are searched, in the order the libraries were linked, then the existing
`--c-include` directories. The source never contains a path. A header found in no such place keeps
the current "header not found" diagnostic, now naming the libraries that were searched.

`import c` still translates only; it does not compile C. The implementation of the declared
functions comes from the `link_c_*` calls. An imported function whose library is not linked keeps
**E4904** at link, with a note naming the libraries that export that header.

### 5.6 Authority and execution (D15)

- `b.c.*` actions execute at `tn build`, `tn run` and `tn test`. `tn check` executes none and writes
  nothing outside the generated-source directory (Phase 44 §17).
- Only the root package's C libraries are compiled by default; a dependency's `b.c.*` actions need
  `--allow-dependency-actions` (E4434), exactly as other actions do.
- The compiler runs with the reduced environment of Phase 44 §17 plus the variables the library
  declared.
- A C compile failure is reported with the compiler's own diagnostic text, attributed to the
  declared library and file (closes G5), under a new code (§8).

## 6. Target facts and compile-time `if` (D10-D12)

### 6.1 The facts

| Fact | Type | Source |
|---|---|---|
| `target.os` | string | from the target triple (`"windows"`, `"linux"`, ...) |
| `target.arch` | string | from the triple (`"x86_64"`, `"aarch64"`) |
| `target.abi` | string | from the triple (`"msvc"`, `"gnu"`) |
| `target.pointer_bits` | integer | already known to the compiler (`TyCtx::pointer_bits`) |
| `target.endian` | string | `"little"` or `"big"` |

They are strings, not an enum, so a triple the compiler has not seen before (a console, a custom
OS) works without a spec change, and one `if` can match a family (`target.os == "linux" ||
target.os == "ps5"`). Today the compiler knows only two target profiles (Phase 33 v1); facts for a
target outside them are read from the triple text and carry no other guarantee.

A reserved `host.*` namespace with the same names is **not** part of this design; it is noted so the
two are never confused if an action later needs it.

### 6.2 The `if`

When the condition of an `if` folds with the existing constant evaluator (target facts, literals,
`const` values, `==`, `!=`, `&&`, `||`, `!`):

- **both** arms are type-checked under the ordinary rules;
- only the selected arm is lowered, as a language guarantee, not an optimization left to LLVM.

An `if` whose condition does not fold is an ordinary run-time `if`.

Both arms being checked is the safe default: a typo in an arm for another target is found on every
machine, and meaning never depends on the target. Code that is only valid for one target still has
two ways in: a body-less `extern(C)` declaration is valid on every target and is never referenced
(so never linked) from an unselected arm; and an arm that genuinely must not be checked uses `when`
(D12).

### 6.3 In `build.tn`

The evaluator evaluates a folding `if` and executes only the selected arm. It stays straight-line
and restricted: no loops, no arithmetic, no user functions, and it still does not read the file
system. A condition that does not fold is E4432. The unselected arm is parsed and its builder calls
are validated against the builder surface, but not executed.

```
let helpers = b.c.static_library("ffi_helpers");
helpers.add_source_tree("c/common");
helpers.add_include_dir("c/include");
helpers.export_header("c/include/helpers.h");

if (target.os == "windows") {
    helpers.add_source_tree("c/windows");
    helpers.add_define("WIN32_LEAN_AND_MEAN", "1");
} else if (target.os == "linux" || target.os == "ps5") {
    helpers.add_source_tree("c/posix");
} else {
    helpers.add_source_tree("c/generic");
}
```

The graph therefore depends on the target. `--emit-build-graph` prints it for the current triple,
and the triple is already part of every `ActionKey`.

### 6.4 In ordinary source

```
if (target.pointer_bits == 64) { wide_path(); } else { narrow_path(); }
```

This is the new capability the owner identified: target-specific code in the program itself,
selected before code generation. It closes the target-fact part of Phase 55 **P55-05**, whose
closure criterion was "a concrete consumer".

### 6.5 Unknown strings

Comparing `target.os` with a string the compiler does not recognize as a known system is a
**warning**, not an error, so `"ps5"` and future targets keep working while `"windwos"` is still
reported. The code is **W4436** (§8; emitted since 2026-11-17). The recognized value is the closed
list of `build/src/target_facts.rs` **or** the configured target's own value for that fact, so a
triple outside the list (`--target-triple=x86_64-unknown-haiku` with `target.os == "haiku"`) is
silent while a misspelling is reported on every target; `pointer_bits` and `endian` are closed by
nature and take no union.

## 7. Tests (D14)

### 7.1 Direction 1: TypedNative calls C

A suite declares its C once, at the suite:

```
let helpers = b.c.static_library("ffi_helpers");
helpers.add_source_tree("c");
let ffi_tests = b.test_suite("ffi", "tests/ffi");
ffi_tests.link_c_static(helpers);
```

Every `.tn` of the directory is a test; its `//@ run-pass` and `.expected` sidecar stay as data. A
fixture that needs a different C code is a directory with its own `package.tn.json` and `build.tn`,
the same shape as the directory fixtures under `tests/modules/`. No file carries C configuration.

Measured effect: only four `check-only` fixtures are blocked for lack of a C provider (three in
`tests/ffi`, `tests/public_abi/bodyless_import_check`); one helper unblocks all of them. The larger
benefit is new fixtures for callbacks, globals, structs by value and native ABI, which cannot be
written today.

### 7.2 Direction 2: C calls a TypedNative library

```
let engine = b.library("engine", b.source("src/engine.tn"));
let host = b.c.executable("engine_host");
host.add_source_file("c/host_main.c");
host.link_typednative_library(engine);
```

The suite builds `engine` as a shared library, compiles the C program against its import library
(Windows) or shared object, runs it and compares its output. Prerequisite **G7**: either a header
generator for `extern(public)` (so the host does not write `__asm__("tn_public...")` by hand) or an
accepted convention that the C host declares the symbols itself; the current `caller.c` does the
latter.

### 7.3 The runner

Executing tests is not done by `tn test` today (it only checks); execution is a serial Rust test
that copies only sibling `.tn` files and does not use `Scratch`. `b.test_suite` needs a single
executing runner that honors the graph's link inputs, builds under `Scratch`, and runs tests in
parallel. This is the largest implementation item and is called out as such in §11.

## 8. Diagnostics (codes assigned in Phase 44 §7, rev 21)

Assigned: a missing source, include or test directory is **E4435**; a wrong kind of path **E4436**; a failed
C compilation **E4437**; a wrong library kind at link **E4438**; `exclude_source` matching nothing
**W4435**; an unrecognized value compared with a target fact **W4436**. The table below is the original
list of conditions.

| Condition | Stage | Notes |
|---|---|---|
| a declared C source file does not exist | graph freeze | names the library and path |
| `exclude_source` of a path not in the expansion | graph freeze | warning or error: open |
| a directory given to `add_source_file`, or a file to `add_source_dir` | graph freeze | |
| C compilation failed | execution | carries the compiler's text and the library |
| undefined symbol at link, with libraries declared | link | names the libraries and the missing symbol (refines E4904) |
| `link_c_static` given a shared library, and the reverse | analysis | type error |
| `if` condition does not fold in `build.tn` | analysis | E4432 |
| `target.os` etc. compared with an unknown string | analysis | warning |
| include directory does not exist | graph freeze | |

The existing codes E4414, E4432, E4433, E4434 and E4904 are reused where they already describe the
condition. No number is chosen here: that is an owner decision.

## 9. Spec changes required

| Document | Change |
|---|---|
| Phase 44 | §16-§17: the `b.c` group, source expansion in the freeze stage (D9), link inputs in `BuildGraph`, `b.test`/`b.test_suite` leave "Deferred", the compile-time `if` in the evaluator; CHANGELOG first, revision bump, banner, README and IMPLEMENTATION_PLAN sync |
| Phase 49 | §7: header resolution through linked libraries' include directories (5.5); L12 corrected (`--link` exists since Phase 53 rev 34) |
| Phase 33 (and 42) | the target facts as constants; the constant evaluator knows them |
| Phase 03 | the `if` rule of 6.2 |
| Phase 55 | P55-05 closed for `target.*` operands in `when` predicates |
| Phase 00 | **no change** (no directive is added) |

The phase that owns the compile-time `if` rule is to be decided; it affects ordinary source and is
the broadest change in this note.

## 10. Alternatives considered

| Alternative | Why not |
|---|---|
| `//@ c-source:` directive per fixture | rejected by the owner: configuration scattered across files is hard to maintain (D1) |
| flat names `b.c_library`, `b.c_executable` | pollutes `build.Context`; harder to discover than one group (D2) |
| `b.clang.*` | names the tool, not the responsibility (D3) |
| `build_static` / `build_into_static` | verb implies immediate execution; `build` is a contextual word; the second is ambiguous (D5) |
| `for_os("windows")` scopes with a closed OS list | cannot express a target outside the list; rigid (D10) |
| `when (target.os == ...)` in `build.tn` | `when` is for structural metaprogramming; the values are known at compile time and `if` suffices (D12) |
| a closed enum for `target.os` | breaks custom targets such as consoles |
| lazy analysis of the dead arm (Zig-style) | valid code differs by target; errors appear only on some machines |
| one action per library instead of per file | no incremental rebuild |
| expanding directories inside the evaluator | breaks "the evaluator never reads the file system" (D9) |
| embedding a C compiler | out of scope; clang is already required to link |

## 11. Open questions

| ID | Question | Impact | Closure criterion |
|---|---|---|---|
| Q1 | Final spellings (D3-D7) | public API | owner review; semantics are frozen, names are not (Phase 44 risk table) |
| Q2 | Diagnostic codes of §8 | spec | **closed 2026-11-14**: E4435-E4438, W4435, W4436 |
| Q3 | Does a condition that must fold in ordinary source need an explicit marker (`if const (...)`)? | guarantee strength | first consumer that needs the guarantee |
| Q4 | Should `target.has_feature("avx2")` exist? Values vary with `--target-cpu=native` | optimization use | after the five basic facts land |
| Q5 | Which phase owns the compile-time `if` rule (§9)? | spec ordering | **closed 2026-11-14**: Phase 03 §5.12 (the rule), Phase 33 §13 (the facts), Phase 42 §14 (the evaluator operands) |
| Q6 | Header generation for `extern(public)` (G7) | C host tests | decide generator vs convention |
| Q7 | The executing runner for `test_suite` (§7.3): extend `tn test`, or unify with the sidecar suite | largest cost | recorded as **OPEN-44-T1** (Phase 44 §21.5); design note before any code |
| Q8 | Windows MSVC (`cl`, `lib`) as the C toolchain; only clang with `lld-link` is measured | portability | **decided 2026-11-14**: v1 toolchain is clang (Phase 44 §20.4); MSVC unsupported until measured |
| Q9 | Linux and macOS behaviour, including the `__asm__` symbol label | portability | not measured |
| Q10 | The cost of `clang -c` per file at scale and under antivirus | cache design | measure with the real corpus |
| Q11 | `import c` for system headers (G8) | libc interop | independent of this design; `abs`-style tests need a local header meanwhile |

## 12. Suggested order

1. Record the spec changes of §9 (CHANGELOG first).
2. Target facts and the compile-time `if` (§6): independent of C, and useful on its own.
3. `b.c.static_library`, source expansion, `-MD` actions and `link_c_static` for executables
   (closes G1, G2, G4, G5).
4. Header resolution through linked libraries (5.5).
5. `b.test` and `b.test_suite` with the executing runner (closes G6); convert the four blocked
   fixtures.
6. `b.c.executable` and `link_typednative_library`, after Q6.

Steps 1-2 can be done without any C. Step 3 alone makes real projects usable.

## 13. Traceability

| Owner direction | Decision | Section |
|---|---|---|
| configuration only in `build.tn` | D1, D14 | 3, 7 |
| everything C under one parent | D2, D3 | 3, 4 |
| explicit kind in the name | D4-D6 | 3, 4 |
| a whole directory | D7, D9 | 4, 5.1, 5.2 |
| relative paths | D8 | 5.1 |
| OS-dependent inclusion, any target (PS5) | D10, D11 | 6 |
| `if`, not `when`; code-level optimization | D11, D12 | 6.2, 6.4 |
