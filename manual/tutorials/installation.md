# Install TypedNative

**Research use only. Do not use in production.** TypedNative’s standard
library has not undergone an independent external security audit.
[Read the security policy](../../SECURITY.md).

- For the public download, follow [v0.0.1 Developer Preview](#published-preview).
- For the unpublished v0.0.2 candidate, see [standalone setup](#standalone-candidate)
  and [VS Code integration](#optional-vs-code-setup).

## Standalone candidate

**v0.0.2 is unpublished.** Use [v0.0.1](#published-preview) for downloads
available today. The following steps apply after official signing and
publication. Do not install rehearsal binaries or trust test signatures.

Already using v0.0.1? Start with the [migration guide](../migration.md).
It covers manual archives, managed installations and rollback. See the
[release notes](../../RELEASE_NOTES.md) for the changes and limitations.

Choose your platform on [GitHub Releases](https://github.com/TypedNative/typednative/releases).
Download the installer and its `.minisig`. The SDK manager can get the
matching VSIX for you. Download the VSIX and its signature separately
only if you choose manual installation.

| System | Installer | Optional VS Code extension |
| --- | --- | --- |
| Windows x64 | `tn-sdk-0.0.2-windows-x64.exe` | `typednative-win32-x64-0.1.0.vsix` |
| Linux x86-64 with glibc 2.28+ | `tn-sdk-0.0.2-linux-x64` | `typednative-linux-x64-0.1.0.vsix` |

Run as your own user. For ordinary executables the SDK includes LLVM-MinGW
on Windows or Zig on Linux. You need no developer shell, compiler checkout,
Rust, Python or system C compiler. Shared libraries, general C package
linking and custom TLS builds still need a supported Clang environment.

### Verify the download

A valid signature ties the selected file to the release signing key.
It says nothing about the safety or correctness of the code inside.

Keep the downloaded names and save the matching `.minisig` beside each
installer or VSIX. Before opening either file, choose one verification method.

- **Browser** (when this version of the manual is published). Open
  [Verify downloads](https://typednative.github.io/typednative/verify.html)
  directly from the trusted manual. Drop or select the file and its signature
  together, or both pairs for the same platform. If a file is missing,
  add it and repeat the selection. Check the version and every filename in
  the result before following the platform instructions. The page checks the original signed names and
  signatures locally with the release public key. It does not upload files.
  Never use a verifier supplied by an unknown download mirror.
- **Terminal**. Use an independently trusted Minisign installation.
  Replace `FILENAME` with the exact filename from the table.
  Check the key against a [trusted copy](../../scripts/phase65/release.pub)
  and stop on verification failure.

```sh
minisign -Vm FILENAME -P RWSYgwgQdy+SgqLTDNKNcG7Vb0jjK+2w+peYeb+6sNrTev9CjVIhoa2A
```

### Install and start

The installer downloads and verifies the matching `.tar.zst` archive and signed tag.
It includes the decompressor. No separate Zstandard installation is needed.
Use the installer from this release because older managers only read TAR files.
Keep the installer outside the installation directory for updates and removal.

On Windows, double-click the verified installer. Check the version and
destination, then choose **Install**. The progress window shows package
verification, extraction and the compiler diagnostic. Keep the console open.
If setup fails, correct the reported problem and choose **Retry**. Reopen the installer
to **Update** to that installer's version or **Uninstall** all managed
versions. Removal requires confirmation. **Cancel** leaves the SDK alone.
After a successful check, setup offers to install the extension if it
finds a standard VS Code installation. Choose **No** to skip it.
You can also open the dialog from a terminal with `--gui`.

For a command-line install in Windows PowerShell, run this from your
download directory

```powershell
.\tn-sdk-0.0.2-windows-x64.exe install --version v0.0.2
```

Restart the terminal application to load the user PATH.

Linux, in your download directory

```sh
chmod +x tn-sdk-0.0.2-linux-x64
./tn-sdk-0.0.2-linux-x64 install --version v0.0.2
. ~/.profile
```

Run `tn --version` and expect `tn 0.0.2`. Use `tn doctor --verbose` if
the wrong compiler is selected or a tool is missing. Continue with
[your first project](getting-started.md#standalone-first-run).

### Optional VS Code setup

If you skipped the Windows prompt or use Linux, run this in a new terminal

```sh
tn sdk vscode
```

The manager uses the globally active SDK from `tn sdk list`. It checks the
signed tag, release inventory, file digest and Minisign signature before
asking VS Code to install the matching VSIX. Windows setup detects the
standard per-user and system installations. Linux needs `code` on PATH.
For `tn sdk vscode --offline DIR`, put these files from the same release in
`DIR`. The SDK must already be installed.

- `verified.json`, `SHA256SUMS`, `SHA256SUMS.minisig` and `v0.0.2.tag`
- The VSIX for your platform and its matching `.vsix.minisig`

Restart VS Code. Open the Command Palette, run **TypedNative: Check SDK and
Toolchain**, then **TypedNative: New Project...** and choose **Application**.
The VSIX includes its language server. Native debugging requires LLDB or
CodeLLDB. If installation fails, the SDK remains usable. For a custom
editor location, verify the VSIX as described above and choose
**Extensions → … → Install from VSIX…**.

### Manage your SDK

Run `tn sdk list --json` to compare the active default with the SDK selected
by the current project. Use `tn sdk use 0.0.2` to activate an installed
version. See [project pins](../migration.md#check-the-upgrade),
[rollback](../migration.md#roll-back-a-managed-sdk) and
[removal](../migration.md#remove-an-sdk).

### Offline setup

On a connected machine, collect these official files from the **same**
v0.0.2 release. Keep the filenames intact.

- Your platform's installer and its `.minisig`.
- `SHA256SUMS`, `SHA256SUMS.minisig`, `verified.json` and `v0.0.2.tag`.
- Windows x64 uses `tn-0.0.2-x86_64-pc-windows-msvc.tar.zst`.
  Linux x86-64 uses `tn-0.0.2-x86_64-unknown-linux-gnu.tar.zst`.

Transfer the files together. [Verify the installer](#verify-the-download)
before running it. From that directory, append `--offline .` to the
`install --version v0.0.2` or `update --version v0.0.2` command.
Keep the exact version. An offline installation cannot resolve `latest`.
For editor support, include the [VSIX and signature](#optional-vs-code-setup)
and run `tn sdk vscode --offline .` from the same directory.

## Published preview

The [v0.0.1 Developer Preview](https://github.com/TypedNative/typednative/releases/tag/v0.0.1)
supports Windows x64 and Linux x86-64 with glibc. Choose **one** installation
method. The manual download and per-user installer use the same prebuilt
compiler. Building the native installer from source requires Rust once.

| Choose this if… | Method |
| --- | --- |
| You want to try the SDK in one terminal without cloning the repository | [Manual download](#manual-download) |
| You want a persistent user PATH and a managed update command | [Per-user installer](#per-user-installer) |
| You want to work on the compiler or try features after v0.0.1 | [Build from source](#build-from-source) |

## Prerequisites

For **v0.0.1**, `tn check` analyzes a file without creating an executable. To run, build or
test a native program, install the tools for your system first.

- **Windows x64** — Install LLVM with Clang, the MSVC C++ build tools and
  Windows SDK. Add the LLVM `bin` directory to PATH. Use **x64 Developer
  PowerShell** so the linker can find the Windows libraries.
- **Linux x86-64** — Install Clang, the system linker and glibc development
  headers. On Ubuntu 24.04 the packages are `clang` and `build-essential`.

Run `clang --version` in the terminal you will use for TypedNative.
The first project uses no external libraries. For TLS builds, check the
[additional prerequisites](../../RELEASE_NOTES.md#choose-your-sdk).

## Manual download

1. Open [v0.0.1 release assets](https://github.com/TypedNative/typednative/releases/tag/v0.0.1).
   Choose `tn-0.0.1-x86_64-pc-windows-msvc.tar` for Windows or
   `tn-0.0.1-x86_64-unknown-linux-gnu.tar` for Linux. The source ZIP does
   not include a compiled SDK.
2. Download `SHA256SUMS`, `SHA256SUMS.minisig` and `verified.json` alongside
   the archive. Install Minisign. The Linux extraction example also uses Python 3.12+.
3. Follow [Verify before extracting](../../RELEASE_NOTES.md#verify-before-extracting)
   and the extraction block for your OS. Stop on any verification failure.
   Keep the entire SDK together, including `share/typednative`.
4. Continue in **that same shell**. Its PATH change lasts until the shell closes.

## Per-user installer

Use a trusted checkout of the [current repository](https://github.com/TypedNative/typednative)
containing `install.ps1` and `install.sh`. They invoke the native `tn-sdk`
binary. The v0.0.1 release predates this manager. If you have a trusted
`tn-sdk.exe` or `tn-sdk`, place it alongside the scripts. Otherwise use
stable Rust and Cargo to build just the manager once from the project root.

```sh
cargo build --locked --release --manifest-path tools/Cargo.toml -p tn-sdk --target-dir tools/target
```

The manager includes the release public keys. Installation, migration and
updates work without Python, Git, Minisign or SSH executables.
The installer checks the Minisign signature, SSH tag, archive and installed
files. Run it as your own user from the checkout root.

### Windows

```powershell
.\install.ps1 install --version v0.0.1
```

Open a new x64 Developer PowerShell. If the terminal application still has
the previous PATH, restart it. To use the SDK immediately in the current shell:

```powershell
$env:Path = "$env:LOCALAPPDATA\TypedNative\managed\sdk\bin;$env:Path"
```

### Linux

```sh
sh install.sh install --version v0.0.1
. ~/.profile
```

If your shell skips `~/.profile`, add `~/.local/share/typednative/managed/sdk/bin`
to its PATH instead. The installer accepts `--no-path` for manual configuration.

## Verify the active SDK

```sh
tn --version
clang --version
```

The pinned compiler prints `tn 0.0.1`. To check which executable your shell
selected, run `Get-Command tn` in PowerShell or `command -v tn` on Linux.
Continue with [your first project](getting-started.md#published-preview).

## Select an SDK

The per-user launcher supports `tn sdk list`, `tn sdk available` and
`tn sdk install latest`. Use `tn sdk use 0.0.1` to switch the default, or
`tn +0.0.1 check src/main.tn` for one invocation. Run `tn sdk update` to
install and activate the newest signed release. Older managed installations
can keep their PATH by running `.\install.ps1 migrate` or `sh install.sh migrate`
from the updated checkout. See [project pins and migration](../../scripts/phase66/README.md#manage-versions).

## Update or remove

For a managed SDK, close programs using it and return to the installer checkout.

| Action | PowerShell | Linux |
| --- | --- | --- |
| Update to the newest published numeric version, including previews | `.\install.ps1 update` | `sh install.sh update` |
| Remove the managed SDK | `.\install.ps1 uninstall` | `sh install.sh uninstall` |

Reuse the original `--prefix` if you chose one. For an offline install or a
specific update, see the [installer options](../../scripts/phase66/README.md).
For a manually extracted archive, follow [manual removal](../../RELEASE_NOTES.md#update-or-remove).
Keep projects outside the SDK directory.

## Troubleshooting

| Symptom | What to do |
| --- | --- |
| `tn` is missing or shows another version | Check the resolved executable and PATH in the current shell. Add the directory containing `tn` or `tn.exe`, not the parent of `bin`. |
| The installer exits with 1 | The native compilation check failed. For the standalone SDK, run `tn doctor --verbose`. For v0.0.1, check Clang, headers and linker. |
| The Windows installer reports a lock | Wait for the other installation to finish. Check the destination folder and choose **Retry**. |
| The verifier reports a missing file or mixed platforms | Select the installer or VSIX and its matching `.minisig` together. Use one platform at a time. Stop if verification fails. |
| `tn sdk vscode` cannot confirm the extension | Check the active version with `tn sdk list`. Use a manager and release with VSIX support. Retry [editor setup](#optional-vs-code-setup) or manually install the verified VSIX. |
| The installer exits with 2 | Read its message. Check prerequisites and signatures. Use a new prefix if the destination contains unrelated files. |
| `tn check` succeeds but `tn run` cannot launch Clang | Verify `clang --version` in the same terminal. On Windows use the developer shell. v0.0.1 can report this as E0803. |
| `tn doctor` is interpreted as a filename | The v0.0.1 compiler predates that command. Use the [first project](getting-started.md) to check compilation. |

## Build from source

For the development compiler, install stable Rust with Cargo in addition
to the native tools above. Run these commands in a trusted checkout.

```sh
rustc --version
cargo --version
cargo build --locked --release -p driver --bin tn
```

Use this build in the current shell by prepending its directory to PATH.

- PowerShell — `$env:Path = "$PWD/target/release;$env:Path"`
- Linux — `export PATH="$PWD/target/release:$PATH"`

Run `tn doctor --verbose` to check headers and native linking, or `tn doctor --json`
for scripts. Missing `lldb-dap` only affects debugging. On this development
line native tool failures use E0702 and E0803 describes a possible use after move.
See [project shortcuts](../07-modules-packages.md#project-shortcuts-after-v001)
for commands available after v0.0.1.
