# Phase 66 — Developer experience

> **Revision:** 1 · **Implementation status:** Partial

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
2. **I2.** Discover the nearest package and generate a testable starter.
3. **I3.** Verified per-user SDK installation, PATH setup and guided repairs.
4. **I4.** SDK-first README, setup instructions and troubleshooting.
5. **I5.** Package and test platform VSIX files with bundled language server.
6. **I6.** SDK discovery, environment checks and project creation in VS Code.

## P1 — Daily development

7. Unify learning paths and index the existing course.
8. Publish runnable examples and project templates.
9. Generate module reference pages and editor documentation from one source.
10. Improve editor refactorings and align build and analysis settings.
11. Validate native debugging and improve value inspection.
12. Manage SDK versions, upgrades and uninstall.
13. Evaluate a bundled native toolchain, including size and licensing.

## P2 — Further evaluation

Playground, REPL, translations, additional editors, ownership visualization,
profiling and community templates depend on user feedback.
