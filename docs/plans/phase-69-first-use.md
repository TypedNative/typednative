# Phase 69 — First use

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
3. **I3 · VS Code.** Exercise the packaged extension in a real editor with
   disposable settings, extensions and workspace. Check SDK discovery,
   doctor, project creation, language features, run, tests and debugging.
   Record the actual coverage and any external debugger prerequisite.
