# Phase 68 — Standalone SDK and first run

> **Revision:** 2 · **Implementation status:** Done (local gates only)

GitHub Releases is the only distribution channel. Ship one native SDK,
installer and matching VSIX per host. Initial support is limited to Windows
x64 and Linux x86-64 with glibc. Extend platform coverage only on demand.
Use the Phase 65 signature chain and Phase 67 toolchain and provider gates.
Preparing or testing a candidate must never upload it or tag the working repository.

1. **I1** Assemble both standalone archives into the versioned release
   inventory. Reject wrong targets, missing providers and mismatched hashes.
2. **I2** Distribute independently verifiable native installers. Exercise
   installation with disposable keys, keeping production trust separate.
3. **I3** Include the VSIX for each host alongside the SDK, with its own
   language server. No extension registry or independent publishing step.
4. **I4** Document the first run and distinguish the published preview
   from the local candidate and contributor setup.
5. **I5** Install from signed offline media in clean guests. Check version,
   doctor, project creation, analysis, build, run, tests and removal.

## Distribution compression

Ship Zstandard-compressed TARs for both x86-64 hosts. Keep the installer
directly executable and the VSIX directly installable. Preserve verification
of the previous signed TAR release and measure installation separately
from download. See the [paired benchmark](../../scripts/phase68/README.md#compression-and-install-benchmark).

## Local acceptance

Windows Server 2025 Core and Ubuntu 24.04.5 (glibc 2.39) under QEMU/WHPX
passed offline installation, PATH setup, doctor, init, check, the starter
test, build and run with GC and without GC at -O0 and -O2, then removal.
The Windows gate uses a per-user prefix with spaces. The test compares
the full expected output line for either LF or CRLF.
The test command now selects the same native compiler and ABI as run.
Editor discovery accepts both the native manager marker and the older
Python installation. All 116 editor tests passed on the Windows host,
including both SDK versions and managed selection. Both packaged language
servers responded to symbol, hover and completion queries.
No graphical editor session or hosted release was required for these checks.

See the [rehearsal procedure](../../scripts/phase68/README.md).
Official signatures and publication require a separate decision.
