# Phase 66 — Developer experience

> **Revision:** 2 · **Implementation status:** Done (I1–I13 complete, P2 deferred pending feedback).

The first goal is to go from installation to a running, tested project without
building the compiler from source. Keep explicit file commands compatible.
Qualify each increment on Windows x64 and Linux x64 with glibc.

## P0 — First run

1. **I1, implemented.** Reserve E0803 for possible moves. Native compilation
   failures use E0702 and output writes use E0703. Keep specific diagnostics
   for target options and missing imports. `tn doctor [--verbose] [--json]`
   probes Clang, C headers and linking in a temporary directory without running
   the program or modifying a package. LLDB is optional. Exit 0 means ready,
   1 means the probe failed and 2 means invalid usage. JSON reports version,
   host, ok, clang, lldb_dap, error and help. Installation belongs to I3.
2. **I2, implemented.** For explicit check, build, run, fmt and lint commands
   without a filename, use the nearest package's src/main.tn, then src/lib.tn.
   Never implicitly run a library. A nested manifest stops discovery even if
   no entry exists. Pass custom entry files explicitly. Bare lint selects
   trusted and --release selects -O2. Bare test runs the package's tests
   with a fallback to its tests directory for directive suites. Keep the
   tests directory default outside packages. Explicit paths take precedence.
   See [Phase 44 §22](phase-44-build-packages.md#P44.22.1) for starter files.
3. **I3, implemented.** [Per-user installers](../../scripts/phase66/README.md)
   authenticate the Minisign checksum inventory and the SSH tag, verify the
   selected SDK, configure PATH and check the host toolchain. Reuse the
   Phase 64 lifecycle checks for managed updates and removal. Installation
   targets one SDK at a time. No system packages are installed automatically.
   I12 covers multi-version selection and migration between installation formats.
4. **I4, implemented.** SDK-first README, [installation and troubleshooting](../../manual/tutorials/installation.md)
   and [first project](../../manual/tutorials/getting-started.md). Verify the
   published SDK commands with [first_steps.py](../../scripts/phase66/first_steps.py).
5. **I5, implemented.** [Platform VSIX packages](../../editors/vscode/README.md#package)
   bundle one release server for Windows x64 or Linux x64 with glibc.
   Validate archive contents and run an LSP session on each target. For the
   installed extension host test, set `TN_VSCODE_PACKAGE_ROOT` to the absolute
   installed extension directory and run `npm run test:host` in `editors/vscode`.
   This leaves `typednative.server.path` at its default.
6. **I6, implemented.** [VS Code SDK discovery, toolchain checks and project creation](../../editors/vscode/README.md#create-a-project-in-vs-code).
   Exercise the current compiler and the original v0.0.1 SDK with the extension integration tests.

## P1 — Daily development

7. **I7, implemented.** The [learning path](../../manual/tutorial/README.md)
   connects 13 lessons and six optional labs. Check navigation order, complete
   programs and expected output with `manual/tools/test_site.py`.
8. **I8, implemented.** [Example projects](../../manual/projects/index.md)
   ship in `tn init`. The SDK supplies the template picker in VS Code.
   Exercise generated packages with `cargo test -p driver --test init`.
9. **Implemented.** The [API reference](../../manual/api/index.md) and the VS Code
   server use the same catalog of public declarations and adjacent comments.
   The manual builds module pages in memory. The server loads modules on demand.
   Declarations without prose still show their signatures.
10. **I10, implemented.** Add explicit inferred scalar types and convert integer
    literals between decimal and hexadecimal through LSP rewrite actions.
    Share the nine analysis settings with compiler tasks, debugging and tests.
    See [VS Code](../../editors/vscode/README.md#refactoring-and-shared-compiler-settings).
11. **I11, implemented.** [Native inspection](../../editors/vscode/README.md#inspect-a-stopped-program)
    covers inline locals, struct fields, fixed arrays and owned array children.
    The driver regression suite checks native stops, parameters, optimized
    frames and worker threads. Use the native extension host fixture to test
    the installed adapter with a real breakpoint.
12. **I12, implemented.** The [managed launcher](../../scripts/phase66/README.md#manage-versions)
    selects an explicit version, nearest project pin or global default. Signed
    installs coexist, updates switch the active version atomically, and migration
    preserves the verified legacy SDK and PATH. VS Code shows the effective SDK
    and offers installation, selection, updates and removal. Exercise
    `test_sdk.py` and `test_migration.py` on Windows and Linux with glibc.
13. **I13, evaluated and implemented.** The [installer](../../scripts/phase66/README.md#optional-local-clang)
    can share a local Clang across SDK versions. Retain the existing default.

### Native toolchain review

Measured logical file bytes with `test_toolchain.py` on x86-64. The SDK column
includes the version receipt. The prefix includes the manager, launcher,
inventory and one installed SDK. The signed v0.0.1 downloads remain unchanged.

| Host | SDK | Clang driver | LLD | Builtin headers | Total prefix |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows, LLVM 22.1.0 | 70,394,655 | 108,426,240 | 72,396,800 | 15,597,273 | 267,047,891 |
| Ubuntu 24.04, LLVM 18.1.3 | 67,775,963 | 140,592 | system linker | 13,366,153 | 81,354,291 |

Windows adds 187.3 MiB per manager. The entire local LLVM tree measured
3,481,992,336 bytes, including other tools and possible hard link aliases.
Clang in this build invokes LLD. Copying just the driver and headers failed
at launcher link time, so the installer also copies an adjacent lld-link.exe.
Keep the Visual Studio C++ tools and Windows SDK installed.

Linux adds 12.9 MiB locally. The ELF loader also resolved libclang-cpp.so.18.1
(64,796,088 bytes) and libLLVM.so.18.1 (123,215,144 bytes) on the host.
These two libraries alone account for another 179.3 MiB outside the prefix.
Keep the host linker, startup objects, libc development files and the
compiler's dynamic dependencies installed. This option covers normal native
builds and does not supply sanitizer runtimes or cross toolchains.

The clean-prefix test removed system Clang from PATH, verified the signed SDK,
checked the compiler selected by doctor, built and ran a program printing 42,
rejected foreign content and uninstalled. Windows passed all 11 installer
tests. Linux under QEMU passed 10 and skipped the Windows registry test.
Both passed the signed legacy migration test.

**Distribution decision.** Do not publish the local copy or add it to the
default SDK. No platform sysroot is included. Any future downloadable
toolchain requires a separate signed manifest, an update policy and a
component inventory tied to the exact binaries.

- Review Clang, LLVM, LLD and builtin headers under the
  [LLVM licensing policy](https://llvm.org/docs/DeveloperPolicy.html)
  (Apache-2.0 WITH LLVM-exception). Include applicable license texts,
  attribution and NOTICE material and check individual files and linked
  third-party components against [Apache 2.0 section 4](https://www.apache.org/licenses/LICENSE-2.0).
  The exception for code embedded in compiler output does not clear
  redistribution of the compiler itself.
- Keep Microsoft tools and SDK files outside the bundle. Check each proposed
  file against the applicable product terms and [Microsoft redistribution lists](https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution)
  for the precise product version before any inclusion.
- Leave Linux system packages to the distribution. A portable sysroot would
  require a separate audit of glibc, GCC runtime, binutils, shared libraries
  and distro-specific copyright files, including source obligations.
  The project's MIT OR Apache-2.0 choice applies to its own code.

## P2 — Further evaluation

Playground, REPL, translations, additional editors, ownership visualization,
profiling and community templates depend on user feedback.
