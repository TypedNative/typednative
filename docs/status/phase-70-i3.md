# Phase 70 · I3 offline installation rehearsal

This gate uses the [I2 output hashes](phase-70-i2.json) for the
[qualified source](phase-70.md). All eight inputs must match. Test copies
get temporary Minisign signatures and an SSH tag in a disposable clone
without a remote. Only the two test managers use replacement public keys.
The original managers reject this trust and accept the genuine v0.0.1
release. The archives, compilers and native packs stay byte
identical to I2. The first run uses the I2 extensions. The corrected
run replaces only the editor companions and updates test metadata. Keep rehearsal files out of release storage.

| Transition | Windows x64 | Ubuntu 24.04.5 x86-64, glibc 2.39 |
| --- | --- | --- |
| Empty prefix → 0.0.2 | 4/4 | 4/4 |
| Single-version 0.0.1 → managed 0.0.2 | 4/4 | 4/4 |
| Explicit rollback to 0.0.1 | 4/4 | 4/4 |
| Reactivate 0.0.2, remove 0.0.1 and uninstall | Pass | Pass |

Each row with four builds covers GC and `--no-gc` at `-O0` and `-O2`.
Both 0.0.2 rows run doctor, project creation, check, tests, build,
the generated executable and `tn run`. Each requires four distinct
precompiled runtime hits. Rollback builds and runs the Phase 67 runtime
fixture with the original platform prerequisites. A mismatched SSH tag must
leave the previous compiler and single-version receipt intact. The test
also checks refusal of implicit downgrade and active version removal, and
explicit selection of the other compiler using `+0.0.2`.

Windows used a temporary profile, empty prefix and system-only PATH for
the standalone CLI. The developer host has Visual Studio installed. This
run does not establish absence of machine-wide dependencies on a fresh
Windows guest. The Windows setup test also exercised cancellation, retry,
progress, offline installation, update and removal. Linux used a diskless
QEMU guest with no development tools at first install. It checked shell
PATH setup and removal before adding Clang for the previous SDK. Both
platforms reconstructed the old single-version layout using the verified
0.0.1 SDK and receipt metadata.

## Editor coverage

The Linux recording CLI verifies that missing Code, a bad VSIX signature
and modified extension bytes cannot cause an unverified installation. The
positive case checks the staged bytes, version query and cleanup.

The original Linux extension looked for `target/debug/main` after a
successful build. The compiler emits `main.exe` even for ELF binaries.
The fix matches the compiler for package and single-file launches.
Explicit executable paths remain unchanged. Both corrected VSIX files
have 343 entries each. Only `extension/out/debugConfig.js` changed
inside each archive. Repackaging both with the same LSP and timestamp
reproduced both corrected files byte for byte. The [local inventory](../../scripts/phase70/editor-trial.json)
pins the test replacements, report and checksum list separately from I2.

Code 1.151.1 passed all six checks on Windows and Ubuntu under Xvfb
as an unprivileged user. Each installed the signed test VSIX with the
real CLI into an isolated profile. The extension detected the SDK,
ran doctor, created an application, ran and tested it, and used the
bundled language server for hover, definition and completion. LLDB
stopped at line 7 and inspected scalar, struct and array values. These
are desktop journeys at default settings, separate from the CLI matrix.
Windows also exercised the editor after reactivation. No marketplace
upload or online update was performed.

**Requalification.** The original Linux VSIX failed the desktop gate.
The [acc2c14 replay](phase-70-i4.md) passed with the rebuilt pair and
no VSIX overrides. Never sign the original or diagnostic pair.

## Signed Windows guest replay

The [I5 signed candidate](phase-70-i5.md) from `acc2c14` passed on a new
Windows Server 2025 Standard Evaluation Core x64 disk in QEMU with WHPX,
four vCPUs, 6 GiB RAM and no network adapter. The harness checked that
Visual Studio, the Windows SDK and LLVM were absent from the standard
installation directories and no developer commands were on PATH.
The private embedded Python runner was on read-only media, outside PATH.
The harness copied the installer into the user profile and verified
byte equality before running it. The SDK archives stayed on the CD.

| Stage | GC -O0 | Owned -O0 | GC -O2 | Owned -O2 |
| --- | --- | --- | --- | --- |
| Fresh 0.0.2 | Pass | Pass | Pass | Pass |
| Migrated 0.0.1 to 0.0.2 | Pass | Pass | Pass | Pass |
| Rolled back to 0.0.1 | Pass | Pass | Pass | Pass |

Two consecutive runs each passed all 12 cases in separate directories.
The first installation and removal finished before extraction of the
legacy prerequisites. Only the legacy tool check, v0.0.1 install, version queries and rollback builds had
access to those tools through their environment. Both 0.0.2 matrices
used the bundled toolchain and found four distinct precompiled runtime
objects each. The manager rejected a mismatched Minisign signature
before installation and a mismatched SSH tag before migration. The
original receipt and compiler survived the failed update. Reactivation,
explicit version selection, downgrade protection, active-version removal
protection and final uninstall passed. This CLI run complements the
earlier desktop test. Server Core did not run VS Code.

The first trial ran directly from optical media under a short temporary
path. It encountered an access error and a subsequent attempt did not
establish all runtime hits. The final test uses a new user-profile
directory, checks each installation and removes long cache paths with
bounded retries. The v0.0.1 compiler required the VC runtime and an
explicit LLD selection in its private Clang configuration. No release
binary, machine-wide toolchain or antivirus configuration changed.

### Repeat the guest test

Use a trusted checkout with both local signed tags and the [I5 verification
tools](phase-70-i5.md#repeat-verification). The host also needs pycdlib.
Supply the signed directory, the verified v0.0.1 offline directory, an
extracted x64 Python 3.13 embedded distribution and a local archive of
the legacy toolchain. Keep the archive and generated ISO private.
The test used the following paths inside `legacy.zip`.

| Archive paths | Local inputs |
| --- | --- |
| `bin/clang.exe`, `bin/lld-link.exe` (or `bin/link.exe`) | LLVM 22 Clang and LLD in link mode |
| `lib/clang/22/include` | Clang resource headers |
| `bin/*.dll` | MSVC 14.44 x64 runtime DLLs including `vcruntime140.dll` |
| `vc`, `lib/vc` | MSVC 14.44 headers and x64 libraries |
| `ucrt`, `shared`, `um`, `lib/ucrt`, `lib/um` | Windows SDK 10.0.26100.0 headers and x64 libraries |

```powershell
py -3 -B scripts/phase70/guest_windows.py media $signed $legacy $pythonDir $legacyZip $iso
```

Attach the resulting ISO read-only to a fresh offline guest. Run
`GATE.CMD` once from that drive and capture its output, including the
exit marker. Validate the complete log on the host.

```powershell
py -3 -B scripts/phase70/guest_windows.py check $log
```

## Repeat locally

Follow the [I2 prerequisites](phase-70-i2.md#rebuild) with the offline
Cargo cache, Minisign, Git, SSH tools and the verified v0.0.1 offline
bundle including the tag file. Run from the repository root. Choose a
fresh trial path under `target`. Keep all test keys disposable. Use
the Phase 63 Ubuntu image and the Phase 67 native package cache.

```powershell
py -3 -B scripts/phase70/rehearsal.py $candidate $legacy $trial
py -3 -B scripts/phase69/test_setup.py "$trial/test-manager.exe" "$trial/test-only"
py -3 -B scripts/phase70/lifecycle_windows.py $trial $legacy --dap $lldbDap
py -3 -B scripts/phase70/lifecycle_linux.py $vm $trial $legacy "$trial/linux.log" --whpx
py -3 -B scripts/phase70/desktop_linux.py $vm $trial $runtime "$trial/editor.log" --whpx
```

The default rehearsal tests unchanged I2 bytes. To reproduce the
correction, run `npm run package` in `editors/vscode` for each
`TN_VSIX_TARGET` (`linux-x64`, `win32-x64`) using the respective I2
`TYPEDNATIVE_LSP` binary, UTC and the I1 commit timestamp as
`SOURCE_DATE_EPOCH`. Repeat the commands above with a **new** trial
directory and add `--editor-trial` only to `rehearsal.py`.

The desktop runs require compiled extension host tests under
`editors/vscode/out`. Use Code 1.151.1 and LLVM LLDB DAP on Windows.
For Linux, cache the [Linux x64 editor](https://update.code.visualstudio.com/1.151.1/linux-x64/stable)
as `$runtime/code-linux.tar.gz`. Place the packages from
[the Ubuntu test inventory](../../scripts/phase70/desktop-packages.json)
under `$runtime/desktop` by filename. Paths in the inventory are relative
to the Ubuntu archive root. The launcher checks SHA-256 and also searches
the existing Phase 64 and network guest caches. These dependencies are
test inputs only.

## Engineering record

```yaml
spec_ref: "Phase 70 rev 1, status draft"
files_changed:
  - path: "scripts/phase70/"
    why: "Exercise offline migration, runtime choices and installed desktop extensions."
  - path: "editors/vscode/src/"
    why: "Resolve the actual Linux executable for the native debugger."
  - path: "docs/"
    why: "Separate results for the original and corrected extensions."
invariants_preserved: [original I2 inventory, original SDK archives, explicit debug paths, release trust, no publication]
spec_gaps_found: []
tests_added: [matrix completeness, tampered companion, Linux executable name, lifecycle and desktop gates]
commands_run:
  - cmd: "scripts/phase70/rehearsal.py and scripts/phase69/test_setup.py"
    result: pass
  - cmd: "scripts/phase70/lifecycle_windows.py --dap and lifecycle_linux.py --whpx"
    result: pass
    note: "Twelve mode checks on each OS, plus reactivation and removal."
  - cmd: "scripts/phase70/desktop_linux.py --whpx"
    result: pass
    note: "Original VSIX failed to launch the debugger. The corrected test pair passed."
  - cmd: "npm test"
    result: pass
    note: "116 tests with current, managed and legacy compiler paths configured."
  - cmd: "scripts/phase70/distribution.py"
    result: pass
    note: "51 tests and 23,929 site references across 105 pages."
  - cmd: "scripts/phase70/guest_windows.py media, GATE.CMD and guest_windows.py check"
    result: pass
    note: "Signed acc2c14 on clean Server Core. All 12 mode checks, reactivation and uninstall passed."
metrics_exceeded: []
open_risks: [public verification pending I6 approval]
```
