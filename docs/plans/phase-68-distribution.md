# Phase 68 — Standalone SDK and first run

> **Revision:** 1 · **Implementation status:** Partial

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
