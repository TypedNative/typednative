# Phase 67 — Self-contained native toolchain

> **Revision:** 1 · **Implementation status:** Partial

## Scope

Separate the user SDK from compiler development dependencies. Preserve MSVC
compatibility. A Windows GNU target requires its own ABI validation. No driver
default changes during evaluation.

1. **I1 implemented** ([results](../status/phase-67.md)). Prototype Zig cc and LLVM-MinGW against the current Clang path. Compare
   emitted IR, native runtime compilation, linking, output, bytes and timing on
   Windows and Linux. LLVM-MinGW produces Windows binaries only.
2. **I2 implemented** ([driver matrix](../status/phase-67.md#i2-driver-integration)).
   Centralize compiler discovery, target flags, diagnostics and cache identity
   for build, run and doctor. Keep the default Clang path and expose explicit
   Zig cc and LLVM-MinGW choices for executable builds.
3. Qualify Windows GNU alongside MSVC, including FFI, unwinding and debugging.
4. Package minimal Windows headers, import libraries and linker with notices.
5. Qualify glibc version floors and musl for Linux.
6. Prebuild runtime variants and native providers per target.
7. Evaluate direct LLVM and LLD integration against the qualified baseline.
8. Deduplicate headers and cache components by ABI and toolchain fingerprint.
9. Remove Python and external verification tools from SDK management while
   preserving signed installation, rollback and migration.
10. Audit licensing and test clean systems without developer tools.

Require a separate distribution review before publishing any third-party
binaries. Keep experiments under target and record unsupported combinations.
