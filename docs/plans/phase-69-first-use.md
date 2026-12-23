# Phase 69 — First use

> **Implementation status:** Done (local gates only)

Scope stays on GitHub Releases, Windows x64 and Linux x86-64 with glibc.
Use disposable trust and isolated per-user folders. No publishing, registry
distribution or changes to a developer's installed tools.

1. **I1 · Windows setup (local gate passed).** Double-click the native installer, show the
   destination and release, offer install or update and confirm removal.
   Reuse signed setup, locking, PATH management and doctor. Preserve command
   line and managed launcher behavior. Test cancellation and a full offline
   lifecycle with a real window and no user PATH changes.
2. **I2 · Verification (local gate passed).** Simplify authentication of the installer and VSIX.
   Keep the first trust decision independent of the downloaded executable.
   Fail closed on missing or changed inputs. Keep Minisign and SSH checks.
3. **I3 · VS Code (local gate passed).** Exercise the packaged extension in a real editor with
   disposable settings, extensions and workspace. Check SDK discovery,
   doctor, project creation, language features, run, tests and debugging.
   Record the actual coverage and any external debugger prerequisite.

## P1 · First-use guidance (local gates passed)

4. **I4 · Windows setup.** Keep a responsive progress window during signed
   installation, diagnostics and removal. Offer retry on failure.
5. **I5 · Verification.** Guide users through pairing downloads with signatures,
   matching the platform and continuing after successful verification.
6. **I6 · VS Code.** Offer an explicit, optional installation of the matching
   release VSIX. Authenticate it before invoking Code. A missing editor or
   failed extension install must leave the SDK usable.

## Local acceptance

- Windows x64. The setup test starts a fresh console without arguments
  and cancels the native dialog. Explicit GUI runs use a temporary prefix
  and `--no-path`. They reject missing release inputs, install, update to the
  same version, decline removal and then remove the installation.
- The manual builds a standalone HTML verifier with the project's pinned
  Minisign library. It accepts valid installer and VSIX pairs for both
  platforms and rejects missing, duplicate, altered, renamed and wrong-key
  inputs. The new signing procedure authenticates the original filenames.
  The verifier is for newly signed companions. Previous rehearsal files
  are not official downloads.
- VS Code 1.151.1 on Windows x64. The CLI installed the Windows VSIX in
  an isolated extensions directory. The editor found the managed SDK on
  the test PATH, ran doctor, discovered templates and created an app.
  The test supplied the picker choices to the installed project creation
  code. It did not click through the folder picker or open a second window.
  Actual VS Code tasks ran the program and starter test. Editing the app
  exercised hover, definition and completion using the bundled server.
  A native session hit a source breakpoint in the edited starter and
  inspected a scalar, struct, fixed array and owned array of structs.
- The debugger was an external Python-enabled LLDB DAP 23.1.8 with
  `typednative.debugger.arrayFormatter` set to `on` in that test workspace.
  Auto mode with this standalone adapter displays raw pointer and length.
  No debugger is required for normal builds, runs or tests.
- The SDK manager suite passed on Windows and Ubuntu under QEMU. The
  graphical editor gate was Windows-only. No hosted release was used.

- P1 used a disposable signing checkout and the Phase 68 offline SDK
  fixtures. The Windows test recovered from a held lock in the same
  installer process. The offline verifier covered picker and drop events,
  missing counterparts and mixed platforms with the actual WASM verifier.
- The managed command installed the signed Windows VSIX into an isolated
  VS Code 1.151.1 profile and passed the editor journey above. The GUI
  used a recording CLI to exercise refusal, failure and version mismatch.
  Ubuntu 24.04.5 under QEMU used a recording CLI for the signed handoff,
  rejected tampered inputs and completed doctor and removal. The manager
  suite passed 10 tests on Windows and 9 on Linux.

See [reproduction steps](../../scripts/phase69/README.md).
