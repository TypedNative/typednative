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
