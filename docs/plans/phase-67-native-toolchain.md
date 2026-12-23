# Phase 67 — Self-contained native toolchain

> **Revision:** 5 · **Implementation status:** Done (with recorded deferrals)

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
3. **I3 implemented** ([Windows ABI matrix](../status/phase-67.md#i3-windows-gnu)).
   Qualify Windows GNU alongside MSVC for the Phase 49 C boundary, stack
   unwinding and native source debugging on x86-64.
4. **I4 complete** ([package and audit](../status/phase-67.md#i4-windows-gnu-companion)).
   Local Windows GNU companion validated on clean Windows Server 2025 Core
   without Visual Studio. Includes component notices and import checks.
   I10 audits the SDK. Publication requires separate clearance.
5. **I5 complete** ([Linux libc matrix](../status/phase-67.md#i5-linux-libc-matrix)).
   Zig x86-64 GNU targets glibc 2.28. Linux musl uses a separate ABI key
   and dynamic musl loader. Tests cover four glibc releases and musl 1.2.5.
6. **I6 implemented** ([precompiled runtime and providers](../status/phase-67.md#i6-precompiled-runtime-and-providers)).
   Optional pinned packages for the runtime and stdlib fragments by target,
   memory mode and optimization. OpenSSL and c-ares use the supported native
   MSVC and glibc paths. GNU Windows and musl are runtime-only.
7. **I7 implemented** ([installed native SDK](../status/phase-67.md#i7-installed-native-sdk)).
   Include independently pinned companions in the SDK inventory and discover
   them relative to the installed compiler. Preserve source-only installations.
8. **I8 implemented** ([native component deduplication](../status/phase-67.md#i8-native-component-deduplication)).
   Share byte-identical headers and components within one pinned ABI and
   toolchain pack. Preserve logical paths, verification and copy fallback.
9. **I9 implemented** ([native SDK manager](../status/phase-67.md#i9-native-sdk-manager)).
   Install and manage signed releases without Python or external verifiers.
   Preserve explicit rollback and migration from both legacy layouts.
10. **I10 implemented** ([standalone qualification](../status/phase-67.md#i10-standalone-qualification)).
    Audit licenses and dependencies and test core builds on clean Windows and
    Linux. Only marked SDKs opt into bundled compilers. The
    [static provider follow-up](../status/phase-67.md#standalone-static-providers)
    extends executable builds to TLS, std.crypto and explicit DNS on x86-64
    Windows GNU and Linux glibc. Both SDKs include
    [automatic OpenSSL assembly selection](../status/phase-67.md#standalone-openssl-profiles).
    Debugger packaging remains deferred.

Follow-up from the original I7 scope: evaluate direct LLVM and LLD integration
against the qualified baseline. This remains separate from packaging.

Require a separate distribution review before publishing any third-party
binaries. Keep experiments under target and record unsupported combinations.
