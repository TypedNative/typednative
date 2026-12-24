# Migrate from v0.0.1 to v0.0.2

**v0.0.2 is an unpublished research preview.** Follow this guide after
the signed release is available. Until then, use the
[published v0.0.1 instructions](tutorials/installation.md#published-preview).
TypedNative is co-developed with AI. Its standard library has had no
independent external security audit. **Do not use it in production.**

## Identify the installation

Close the editor and any running compiler processes. Save project changes
and keep your projects outside the SDK directory. In a terminal outside
any project, check `tn --version`. Use `Get-Command tn` in PowerShell or
`command -v tn` on Linux to see which executable the shell finds.

| How you installed v0.0.1 | Next step |
| --- | --- |
| You extracted a TAR and added its `bin` directory to PATH | [Install alongside the archive](#manual-archive) |
| You ran the installer or installation scripts and have `receipt.json` at the installation root | [Update in place](#managed-installation) |
| You built `tn` from source | Keep the checkout separate and [install the standalone SDK](tutorials/installation.md#standalone-candidate) in a new directory. |

Download and [verify the v0.0.2 installer](tutorials/installation.md#verify-the-download)
for your platform. The old manager may only understand uncompressed TAR
archives. Keep the new installer outside the SDK directory for removal.

## Manual archive

Leave the original directory intact. Follow [new installation](tutorials/installation.md#install-and-start)
using a fresh destination. An extracted archive has no installer receipt.
Pointing the updater at that directory will fail.

Open a new terminal and check the executable path again. If the shell still
finds the extracted compiler, put the managed `sdk/bin` first on PATH.
Keep the old Clang toolchain available while testing the upgrade.
To revert, restore the original PATH entry and use the old compiler with
explicit source paths. A separate archive will not appear in `tn sdk list`.

## Managed installation

Run the command for your platform from the download directory. If you
previously chose a custom installation root, append `--prefix "DIR"`
using that same absolute path. The root contains `receipt.json`.

**Windows PowerShell**

```powershell
.\tn-sdk-0.0.2-windows-x64.exe update --version v0.0.2
```

**Linux**

```sh
chmod +x tn-sdk-0.0.2-linux-x64
./tn-sdk-0.0.2-linux-x64 update --version v0.0.2
```

The updater verifies the old installation, migrates the single-version
layout when needed and keeps the previous SDK available. If verification
fails, stop and check the files and original destination. Preserve the
receipt. Do not copy files between SDK versions.

## Check the upgrade

Open a new terminal outside your projects and run

```sh
tn sdk list --json
tn --version
tn doctor
```

Expect `tn 0.0.2` and a successful native compile and link. For a managed
upgrade, look for both versions in `installed`. If the diagnostic fails,
run `tn doctor --verbose` and follow [troubleshooting](tutorials/installation.md#troubleshooting).

Inside an existing project, repeat `tn sdk list --json`. The global
`active` version and the project's `selected` version can differ.
The launcher checks a command-line override first, then the nearest
`package.tn.json` pin, then the global default.

- Try `tn +0.0.2 check src/main.tn` on an application before changing its
  default. Substitute your own entry point if different.
- Review any `"compiler": "=0.0.1"` requirement first. The compiler
  still enforces it when you override the launcher. Test a compatible
  requirement on a project branch and keep the original for rollback.
- For a project moving to v0.0.2, set `"sdk": "0.0.2"` in the existing
  manifest. The v0.0.1 compiler predates this field.
- Rebuild native dependencies and run your project's tests. Older projects
  do not automatically gain the new starter test.

If you use VS Code, run [`tn sdk vscode`](tutorials/installation.md#optional-vs-code-setup)
with the new SDK globally active. Restart the editor and run
**TypedNative: Check SDK and Toolchain**. Keep the `tn` command, `.tn`
files and `TN_*` settings. Native tool failures now use `E0702`.
In v0.0.2, `E0803` indicates a possible use after move.

## Roll back a managed SDK

With both versions still installed, switch the default outside a project.

```sh
tn sdk use 0.0.1
tn --version
tn +0.0.2 --version
```

Expect `tn 0.0.1` and then `tn 0.0.2`. The last command applies once.
Restore any project manifest changes before rebuilding with v0.0.1.
Use its original build tools and explicit paths such as `tn run src/main.tn`.
Switch back with `tn sdk use 0.0.2`. The updater refuses downgrades.

## Remove an SDK

After confirming that no projects need the previous version, activate
v0.0.2 and run `tn sdk uninstall 0.0.1`. The manager refuses to remove
the active version. To remove **all managed versions**, close the editor
and use the verified installer from outside the installation root.
Reuse your original `--prefix` if you set one.

| Platform | Remove the entire managed installation |
| --- | --- |
| Windows PowerShell | `.\tn-sdk-0.0.2-windows-x64.exe uninstall` |
| Linux | `./tn-sdk-0.0.2-linux-x64 uninstall` |

Manage the VSIX separately in the Extensions view. For a manual archive,
follow [manual removal](../RELEASE_NOTES.md#update-or-remove).
