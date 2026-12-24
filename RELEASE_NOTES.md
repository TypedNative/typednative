# TypedNative v0.0.2 Developer Preview

> **Release candidate · Unpublished.** The signed public preview is still
> [v0.0.1](#typednative-v001-developer-preview). Use the instructions below
> only after the official v0.0.2 assets appear on
> [GitHub Releases](https://github.com/TypedNative/typednative/releases).
>
> **TypedNative is a research project co-developed with AI. Do not use it in production.**
> No independent external audit has validated the security or correctness
> of the standard library or its native integrations, including cryptography
> and TLS. Use synthetic data. Keep credentials and sensitive workloads out
> of experiments. Read the [security policy](SECURITY.md).

## What changes in v0.0.2

- **Standalone SDK.** Build ordinary executables with the included LLVM-MinGW
  toolchain on Windows or Zig on Linux. The SDK bundles native runtime
  variants, OpenSSL and c-ares. You can run the first project without
  installing Rust, Python, Clang or Visual Studio.
- **Project commands.** `tn doctor` checks native compilation and linking.
  `tn init` creates a starter with a test. Inside a project, `tn check`,
  `tn run` and `tn test` locate the package automatically.
- **Managed versions.** Keep multiple SDKs installed, pin a project to a
  version and switch back without downloading the old SDK again.
- **VS Code.** The optional VSIX includes the language server. It discovers
  the SDK and provides project creation, diagnostics, navigation, tests
  and native debugging. The Linux debugger now finds the ELF executable
  generated with the `.exe` suffix.

## Choose the v0.0.2 installer

| Host | Per-user installer | Optional extension for VS Code 1.88+ |
| --- | --- | --- |
| Windows x64 | `tn-sdk-0.0.2-windows-x64.exe` | `typednative-win32-x64-0.1.0.vsix` |
| Linux x86-64 with glibc 2.28+ | `tn-sdk-0.0.2-linux-x64` | `typednative-linux-x64-0.1.0.vsix` |

Download the installer and its matching `.minisig` from the same release.
[Verify the installer](manual/tutorials/installation.md#verify-the-download)
before running it. Stop if verification fails. The installer verifies the
signed release metadata and unpacks the matching `.tar.zst` SDK.
The source ZIP does not contain the SDK.

- **New installation.** On Windows, double-click the verified installer.
  On Linux, follow the [terminal instructions](manual/tutorials/installation.md#install-and-start).
  Open a fresh terminal and check that `tn --version` prints `tn 0.0.2`.
- **Upgrading from v0.0.1.** Use the **new installer**. Keep a manually
  extracted archive separate. For a managed installation, update the
  original prefix and retain v0.0.1 for rollback. Follow the
  [migration and rollback guide](manual/migration.md).
- **VS Code.** With v0.0.2 active, run `tn sdk vscode` or
  [install the verified VSIX](manual/tutorials/installation.md#optional-vs-code-setup).
  The extension ships alongside the SDK on GitHub Releases only.

## Try the standalone SDK

From a writable directory where `hello` does not exist, run

```sh
tn doctor
tn init hello
cd hello
tn check
tn run
tn test
tn build -O2
```

Expect `Hello, TypedNative` and one passing test. Continue with the
[first project](manual/tutorials/getting-started.md#standalone-first-run).

## Preview limits

Only the two hosts above are supported. There is no macOS, ARM64 or
musl SDK. Shared libraries, general C package linking and custom TLS
builds still require a supported Clang environment. Native breakpoints
and variable inspection require a separately installed debugger such as
`lldb-dap`. Some programs require the garbage collector.

The language, standard library, ABI and package formats may change
between previews. Rebuild native dependencies and test your project
before switching its default SDK. A valid signature authenticates the
download. It cannot establish that a program is safe.

[Report a bug](https://github.com/TypedNative/typednative/issues/new/choose)
or [report a suspected vulnerability privately](SECURITY.md).

---

## TypedNative v0.0.1 Developer Preview

> [!WARNING]
> **Research preview co-developed with AI. Do not use in production.**
> TypedNative’s standard library has not undergone an independent external
> security audit. The signature checks below verify the downloaded files.
> See the [security policy](SECURITY.md) before experimenting.

Create a package with `tn init`, run it with the default garbage collector
and compile a standalone executable with LLVM. The walkthrough ends with
a native test. You can try it without building the compiler from source.

**Preview limits.** Some programs require the collector. The language,
standard library, ABI and project formats can change between preview
versions. Pin the SDK version and rebuild native dependencies on upgrade.

### Choose your SDK

Open the [signed v0.0.1 release](https://github.com/TypedNative/typednative/releases/tag/v0.0.1).
The steps below install the SDK manually for the current shell.
For a persistent per-user installation, see the [per-user installer guide](manual/tutorials/installation.md#per-user-installer).

Download the SDK for your machine, `SHA256SUMS`, `SHA256SUMS.minisig` and
`verified.json`. The automatically generated source archives contain no SDK.
Use the `revision` and `tree` in the authenticated build report to identify
the candidate. The export starts a new Git history.

| Host | Archive | Native build prerequisites |
| --- | --- | --- |
| Windows x64 | `tn-0.0.1-x86_64-pc-windows-msvc.tar` | LLVM with Clang, Visual Studio C++ tools and Windows SDK in x64 developer PowerShell |
| Linux x86-64 with glibc | `tn-0.0.1-x86_64-unknown-linux-gnu.tar` | Clang, native linker and glibc development headers. On Ubuntu install `clang` and `build-essential` |

These examples require no checkout, Rust or Cargo. Keep the SDK directory
intact so the compiler can find its bundled sources. Building TLS providers
on first use can take several minutes. Have Perl and Make available on Linux, or Perl,
NMake and NASM on Windows.
See the [provider prerequisites](scripts/phase63/README.md) before using TLS.
This preview has no native macOS, ARM64 or musl SDK. The Windows executable
has no embedded Authenticode signature.

### Verify before extracting

Use a trusted copy of this guide. From the download directory verify the
checksum file with Minisign using the release public key below. Obtain the
key through a trusted channel independent of downloaded files.

```sh
minisign -V -H -P RWSYgwgQdy+SgqLTDNKNcG7Vb0jjK+2w+peYeb+6sNrTev9CjVIhoa2A -m SHA256SUMS -x SHA256SUMS.minisig
```

Stop on failure. The following commands read the expected SHA-256 from
the verified checksum file. Keep all files in a directory only you can
modify. For both packages,
the report and the SSH tag together, see [full verification](docs/status/phase-65.md#i5--local-signing-and-public-verification).

### Windows

Start in the download directory. Use an absent destination on a local drive.

```powershell
$archive = "tn-0.0.1-x86_64-pc-windows-msvc.tar"
$entry = @(Get-Content -LiteralPath SHA256SUMS | Where-Object { $_ -cmatch ('^[a-f0-9]{64}  ' + [regex]::Escape($archive) + '$') })
if ($entry.Count -ne 1 -or (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $entry[0].Substring(0,64)) { throw "SDK checksum mismatch" }
$sdk = Join-Path $HOME "TypedNative SDK 0.0.1"
New-Item -ItemType Directory -Path $sdk -ErrorAction Stop | Out-Null
tar.exe -xf $archive -C $sdk
if ($LASTEXITCODE) { throw "Extraction failed" }
$env:PATH = "$sdk/bin;$env:PATH"
```

### Linux

Use a shell with Python 3.12+ for tar extraction. Start in the download directory.

```sh
archive=tn-0.0.1-x86_64-unknown-linux-gnu.tar
sdk="$HOME/TypedNative SDK 0.0.1"
python3 -c 'import hashlib, pathlib, sys, tarfile
p, dest = map(pathlib.Path, sys.argv[1:])
expected = [line[:64] for line in pathlib.Path("SHA256SUMS").read_text().splitlines()
            if line[64:] == "  " + p.name]
if expected != [hashlib.sha256(p.read_bytes()).hexdigest()]:
    sys.exit("SDK checksum mismatch")
dest.mkdir()
with tarfile.open(p) as t:
    t.extractall(dest, filter="data")' "$archive" "$sdk" && export PATH="$sdk/bin:$PATH"
```

### First project

Stop if extraction failed. In the same shell, from a writable workspace
without an existing `hello` directory, run the following commands.

```sh
tn --version
clang --version
tn init --name hello hello
cd hello
tn check src/main.tn
tn run src/main.tn
tn build -O2 --no-gc src/main.tn -o hello.exe
./hello.exe
```

Look for `tn 0.0.1` and two lines of `Hello, TypedNative`. The output
filename works on both platforms. To run a native test, save this as
`tests.tn` beside `package.tn.json`.

```tn
import core.testing.assert;

@test
function addition(): void {
    assert(1 + 1 == 2);
}
```

```sh
tn test tests.tn
```

Expect one passing test. If `tn` is missing, check the session PATH and
the extracted bin directory. For `E0803: failed to run clang: program not found`,
install Clang or add its bin directory to PATH. Confirm `clang --version`
in the same shell before retrying. Use a fresh directory if initialization
refuses to overwrite an existing project.

### Update or remove

For projects migrating from TypeNative, keep the `tn` command, `.tn` files
and `TN_*` environment variables. Update hardcoded SDK paths to
`share/typednative`. For VS Code, see the [extension guide](editors/vscode/README.md)
and migrate `typenative.*` settings to `typednative.*`.

These PATH changes last for this shell only. For a new release, verify its
own signatures and hashes, install alongside the old version and test from a
fresh shell with the new bin directory first. Close tools using the old SDK
and remove only its dedicated directory after saving any local changes.
Keep projects outside the SDK. External caches are separate. For managed
upgrades with a trusted checkout, see [offline lifecycle](scripts/phase64/README.md#phase-64-i5--offline-lifecycle).

Ask installation questions in [Discussions](https://github.com/TypedNative/typednative/discussions).
For reproducible non-security bugs, [open an issue](https://github.com/TypedNative/typednative/issues/new/choose)
with the command, OS and compiler version.

Read the [manual](manual/README.md), [known limitations](manual/10-status.md)
and [security policy](SECURITY.md). Original code is licensed under
MIT OR Apache-2.0. Bundled notices are under `share/typednative/licenses`.
