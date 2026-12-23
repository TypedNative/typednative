# First-use checks

Run from a trusted checkout with the [Phase 68 rehearsal](../phase68/README.md).
Use the test installer built against the disposable public keys and the
corresponding signed package directory. Keep the test environment separate
from official trust. Do not publish rehearsal files.

## Windows setup

On an interactive Windows x64 desktop with Python 3 and a writable temp
directory, run

```powershell
py -3 -B scripts/phase69/test_setup.py TEST_INSTALLER OFFLINE_FOLDER
```

The test sends button clicks only to dialogs belonging to its child
processes. Leave those dialogs alone until the test finishes. It redirects
LOCALAPPDATA for the new-console check. Actual installs use a temporary
prefix without changing the account PATH. No administrator rights are needed.
The test holds an installer lock until **Retry**, observes the progress
window and checks opt-in, refusal, failed installation, mismatched version
and success with a local recording Code CLI. Use a rehearsal signed with
authenticated filenames, including the VSIX and its signature.

## Verification

Follow the [manual build](../../manual/BUILDING.md) and run

```sh
python -B scripts/phase69/test_verify.py target/manual-site
python -B scripts/phase65/test_sign.py
```

The first command builds a second verifier under temporary trust and runs
the page script with Node's File and WebAssembly APIs. The official verifier
must reject the temporary signatures. The second exercises signed inventories
and Git tags in a throwaway repository.

## Installed editor journey

Install the rehearsal SDK into a separate prefix with `--no-path`. Use
the path to its managed launcher as COMPILER. Verify the matching local
VSIX with the rehearsal keys. Use a Python-enabled lldb-dap and an installed
VS Code with code.cmd on PATH. Install the locked editor development
dependencies as described in [the extension guide](../../editors/vscode/README.md).

```powershell
pwsh -NoProfile -File scripts/phase69/test_editor.ps1 -Compiler COMPILER -Vsix WINDOWS_VSIX -DebuggerPath LLDB_DAP
```

The script installs the VSIX into a new directory and starts VS Code with a
temporary profile and a blank development harness. TypedNative itself must
load from the installed VSIX. Only the child process receives the SDK path.
The test supplies the app template, name and parent directory directly.
It uses the real launcher, project generator, language server, tasks and
debug adapter. The app's source is edited before the breakpoint check.
The command fails on a missing check, timeout or nonzero process exit.
Find results.json and host.log in the reported run directory under
`target/phase69`. For a manual pass, also select **TypedNative: New Project...**,
choose **Application**, supply a new folder name and open it in a new window.

## Managed extension installation

To exercise the new command in the installed editor journey, replace
`-Vsix WINDOWS_VSIX` with `-Offline OFFLINE_FOLDER`. Use PowerShell 7.
The temporary launcher forwards the verified VSIX to the installed Code
CLI with disposable user data and extensions directories. The manual
VSIX path remains available for comparison.

For Linux, pass the reusable Phase 68 VM directory, a Linux manager built
with rehearsal trust and the matching signed offline release. The optional
`--tests` argument runs the Linux SDK unit test executable in the same boot.
Use `--whpx` on a Windows host with hardware acceleration.

```sh
python -B scripts/phase69/test_linux.py VM_DIR LINUX_MANAGER OFFLINE_FOLDER --tests LINUX_TEST_BINARY
```

The guest uses a recording CLI. It checks missing Code, substituted
signatures, damaged bytes, successful handoff, staging cleanup, doctor
and uninstall. It does not start a graphical Linux editor.
