# Install TypedNative for your user account

The [native manager](../../tools/sdk) downloads and verifies a prebuilt SDK.
The v0.0.1 release predates the manager. Use a trusted manager executable
beside the install scripts, or build it once from a trusted current checkout.

```sh
cargo build --locked --release --manifest-path tools/Cargo.toml -p tn-sdk --target-dir tools/target
```

Run the following commands from the checkout root. The manager embeds
the release keys and requires no Python, Git or external signature tools.

## Windows x64

For compilation, install LLVM
with Clang, Visual Studio C++ Build Tools and the Windows SDK. Open x64
Developer PowerShell.

```powershell
.\install.ps1 install --version v0.0.1
```

Open a new terminal that has inherited the updated **user** PATH. If necessary,
restart the terminal application. The default compiler is
`%LOCALAPPDATA%\TypedNative\managed\sdk\bin\tn.exe`.

## Linux x86-64 with glibc

On Ubuntu 24.04 install the packages `clang build-essential`.

```sh
sh install.sh install --version v0.0.1
. ~/.profile
```

The installer adds a guarded PATH block to `~/.profile`. For shells that do
not read this file, add `$HOME/.local/share/typednative/managed/sdk/bin` to
your shell's PATH manually and use `--no-path` during installation.

## Check your installation

Start outside the SDK in a writable directory without an existing `hello` folder.

```sh
tn --version
tn init hello
cd hello
tn check src/main.tn
tn run src/main.tn
```

Continue with [your first project](../../manual/tutorials/getting-started.md).

The installer runs `tn doctor` when supported. The published
v0.0.1 SDK predates this command, so it compiles a small program instead.
Neither check executes the resulting program. Exit 0 means success, 1 means
the SDK is installed but the native environment check failed, and 2 means
an installer or usage error. On exit 1, check `clang --version`, your native
linker and development headers, then repeat the same install command.
See the [release notes](../../RELEASE_NOTES.md) for extra TLS prerequisites.

## Manage versions

Use the managed `tn` on PATH. A compiler from a manual archive or Cargo
does not include the manager. The native launcher runs the selected
compiler directly. No background service or automatic download runs.

```sh
tn sdk list
tn sdk available
tn sdk install 0.0.1
tn sdk use 0.0.1
tn +0.0.1 --version
tn doctor --json
```

`install` adds a signed SDK without switching an existing default.
`tn sdk update` installs the latest release and switches to it. Use an exact
version or `latest` with either command. Update refuses downgrades. Use
`tn sdk use X.Y.Z` to roll back, then `tn sdk uninstall X.Y.Z` to remove
an inactive SDK. Keep versions needed by other projects. An offline
`tn sdk install 0.0.1 --offline DIR` needs the signed tag file in DIR.

`tn sdk list --json` reports installed, active and selected versions and
the selection source. A leading `+X.Y.Z` overrides the nearest
`package.tn.json` pin for one command. The global default applies otherwise.
A missing pin produces an install hint. For new SDKs use this metadata:

```json
{ "name": "app", "version": "0.1.0", "sdk": "0.0.1" }
```

The original v0.0.1 compiler predates `sdk`. For projects compiled with
that release, replace the `sdk` property with `"compiler": "=0.0.1"`.
An exact compiler requirement also selects a version. Ranges only check
compatibility. The compiler still enforces its requirement after an override.

## Migrate an existing installation

Run `.\install.ps1 migrate` or `sh install.sh migrate` from the trusted
checkout with the same `--prefix` as before. Close running compilers first.
This verifies the original receipt and files, stages the existing SDK using
hard links where possible, then switches directories. Migration is offline
and repeatable. The original PATH entry stays in place. A manual archive
without a receipt must remain separate. Install into a fresh prefix instead.

## Update or uninstall

Close programs using this SDK first. From the checkout root, choose **one**
operation. Use the same `--prefix` on each invocation if you changed it.

| Operation | Windows | Linux |
| --- | --- | --- |
| Update | `.\install.ps1 update` | `sh install.sh update` |
| Remove | `.\install.ps1 uninstall` | `sh install.sh uninstall` |

Without `--version` the installer selects the highest numeric `vX.Y.Z` from
the most recent 100 published GitHub releases, including Developer Previews.
Pin a tag for repeatability. Automatic downgrades are refused. A same-version
update checks existing contents and signatures without extracting another SDK.

Use `--prefix PATH` for a dedicated, initially absent directory. It contains
`sdk/bin/`, `manager/`, `versions/`, `active` and `receipt.json`. Use `--no-path` at first installation to opt out
of PATH management. Updates retain that choice. Removal preserves user
projects and external caches. A modified or unrecognized installation blocks
replacement and removal. Back up your files before restoring the original
contents. After an interrupted operation inspect any adjacent installation
lock or previous backup before retrying.

## Offline installation

Copy `SHA256SUMS`, `SHA256SUMS.minisig`, `verified.json` and your target's
tar file from the [release](https://github.com/TypedNative/typednative/releases/tag/v0.0.1)
into one directory. Also supply the raw signed tag object in that directory. For example, from a trusted
checkout containing the tag, run the following in Bash, preserving LF bytes.

```sh
git cat-file tag refs/tags/v0.0.1 > /media/sdk/v0.0.1.tag
sh install.sh install --offline /media/sdk --version v0.0.1
```

On Windows use `.\install.ps1 install --offline D:\sdk --version v0.0.1`.
Offline updates accept the same flags. Uninstallation requires no download.

Both modes verify the signed checksum file with [Minisign](../phase65/release.pub),
bind its digest and the report revision to the [SSH signer](../phase65/allowed_signers),
then check the archive, extracted manifest and compiler version before activation.
Keep the trusted installer for migration or removal. Update the installer
when the signing keys or archive format change.

## Optional local Clang

For a new prefix or a legacy migration, pass an absolute path to a **trusted**
native Clang executable. Setup runs that executable and copies it, its builtin
headers and the adjacent Windows lld-link.exe when present. For example, use
one of the following commands from a trusted checkout.

```powershell
.\install.ps1 install --bundle-clang "C:\Program Files\LLVM\bin\clang.exe"
```

```sh
sh install.sh install --bundle-clang /usr/bin/clang-18
```

Use `migrate` in place of `install` for a single-SDK prefix. An existing
multi-version manager rejects this flag. Use a separate `--prefix` to change
the compiler or refresh its security patches. All versions share one copy
under `manager/native`. The launcher prepends its bin directory to PATH for
its process tree only. Check the selected compiler with `tn doctor --json`.

Keep the platform dependencies above installed, including shared LLVM
libraries on Linux. SDK signatures cover the SDK alone. The local compiler
comes from your machine and is inventoried for updates and removal.
See the [size and distribution review](../../docs/plans/phase-66-developer-experience.md#native-toolchain-review).

## Regression tests

See the [native manager checks](../../docs/status/phase-67.md#i9-native-sdk-manager).
The Python scripts in this directory are retained for legacy fixtures
and compatibility tests. Neither installation script launches them.
