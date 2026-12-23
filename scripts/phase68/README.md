# Rehearse the x86-64 release

Use a clean, trusted checkout. The commands below stage a local candidate
only. Do not distribute the test keys, managers, archives, tag or signatures.
The rehearsal has its own local Git refs and no remote. Its two public
keys replace the manager trust anchors only in that copy.

## Prepare

Use the [Phase 67 build environment](../../docs/status/phase-67.md#repeating-the-gate)
including the static Windows CRT flags, Linux glibc 2.28 linker, pinned
toolchains and both provider profiles. Build both drivers from this checkout.
Build both VSIX files under editors/vscode with `npm run package` once
per TN_VSIX_TARGET (`win32-x64`, `linux-x64`). Use matching local dependencies.
The release tool reads the extension version from package.json.

Run the commands below from the repository root. Uppercase file arguments
stand for local build inputs. Use fresh output directories for each revision.
Minisign, Git and ssh-keygen are maintainer tools on the signing host.
Use Python 3.14+ with compression.zstd for staging and record its libzstd
version for reproducibility. The installer embeds the project's Zstandard
decoder. Use `tn-sdk --zstd-license` to view its license.

```sh
python scripts/phase68/rehearse.py target/test-signer
python scripts/phase67/zig_runtimes.py target/zig-rt
```

Build the two native managers from **target/test-signer/tools/sdk/Cargo.toml**
using a separate Cargo target directory. Keep the same locked dependencies
and release flags. Supply their paths as WIN_MANAGER and GNU_MANAGER.
Never put a rehearsal executable in a production build cache.

Keep target/zig-rt and its printed SHA-256 (RT_PIN) together as versioned
build inputs, like the native providers. Generate them once with Zig 0.17.1
and llvm-strip. Zig may vary internal symbol names between cold builds.
Reuse the pinned archives for each reproduction. The SDK manifest covers
all three archives. The installed SDK needs no writable shared Zig cache
from the build host.

Build Windows objects on Windows with WIN_TN from this revision and the
pinned I4.zip. The Windows runtime step prints WIN_NATIVE_PIN for the
combined directory. Record with the same bundled LLVM-MinGW configuration
used after installation. Its manifest digest stays in the key when moved.

Use the host driver built from this revision for HOST_TN. The Linux runtime
step prints NATIVE_PIN for the combined provider and object directory.
It records GC and owned objects at -O0 and -O2 against the exact target
Zig manifest. The cross compiler needs Zig 0.17.1. Keep the directory and
pin with RT_PIN for reproducible builds. Each guest requires four
distinct object hits and checks the programs. Missing variants outside
this matrix retain the normal source fallback. The SDK keeps libc headers
for the supported x86-64 Linux and Windows ABIs, plus license notices.

```sh
python scripts/phase67/windows_runtime.py WIN_TN I4.zip target/win-native --providers WIN_PROVIDERS WIN_PIN
python scripts/phase67/standalone.py windows WIN_TN WIN_MANAGER I4.zip target/win.tar --providers target/win-native WIN_NATIVE_PIN --candidate
python scripts/phase67/linux_runtime.py HOST_TN target/linux-native --providers LINUX_PROVIDERS LINUX_PIN --zig-runtimes target/zig-rt RT_PIN
python scripts/phase67/standalone.py linux GNU_TN GNU_MANAGER ZIG.tar.xz target/linux.tar --providers target/linux-native NATIVE_PIN --zig-runtimes target/zig-rt RT_PIN --candidate
python scripts/phase68/release.py target/win.tar target/linux.tar target/rc --managers WIN_MANAGER GNU_MANAGER
python scripts/phase68/rehearse.py target/test-signer --sign target/rc
python scripts/phase68/guest.py target/test-signer target/rc --linux VM --log target/guest.log --whpx
python scripts/phase68/guest.py target/test-signer target/rc --windows-iso target/test.iso
```

Run GATE.CMD on the read-only ISO inside a fresh Windows Server Core
evaluation guest without developer tools. Use a disposable account.
Require four passed modes and TN_68_OK on each guest. Linux also requires
TN_VM_EXIT=0. Both installations use offline inputs and verify the same
signatures as online installation. The host checks the signatures on the
installers and extensions before creating the media. The clean guests
exercise the SDK, without a graphical editor. Exercise the extension
separately with TN_TEST_SDK, TN_TEST_MANAGER and TN_TEST_LEGACY_SDK pointing
to the installed launcher, launcher and original preview compiler respectively.
Set TN_TEST_STANDALONE=1 for the no-PATH positive test.

## Compression and install benchmark

Keep the Phase 67 TARs as build inputs only. The default release pair is
`.tar.zst` (level 19). The encoder reads each TAR in blocks and checks
the decoded digest before staging. SHA256SUMS covers the distributed bytes.
The signed report binds both those digests and the original TAR digests and
lengths. Install first authenticates the download in temporary storage,
then decodes one frame directly into the existing safe TAR extractor.
It limits the decoder window to 32 MiB, bounds each archive below 1 GiB,
checks the entire TAR including padding and verifies the installed tree.
The original v0.0.1 signed TAR format remains supported.

For a paired comparison use the same two input TARs and managers as above.
The baseline uses temporary Git refs and the same disposable signing keys.
Run this before disposing of the test signer. Never publish the baseline.

```sh
python scripts/phase68/release.py target/win.tar target/linux.tar target/plain --managers WIN_MANAGER GNU_MANAGER --plain-tar
python scripts/phase68/rehearse.py target/test-signer --sign target/plain --baseline
python scripts/phase68/bench_install.py target/plain target/rc target/windows.log
python scripts/phase68/bench_install.py target/plain target/rc target/linux.log --vm VM --whpx
```

Each platform times three fresh installs per format in ABBAAB order.
Timing includes signature verification, extraction, activation and doctor.
It excludes download, VM boot, PATH edits, version confirmation and
uninstall. The Linux guest uses a RAM filesystem. Compare formats within
one host. File and compiler caches may be warm after the first sample.
Use a second log and add `--packed-first` to reverse the order on a new boot.

### Local x86-64 measurements

Both inputs used the same installer, revision and expanded TAR per host.
The encoder used libzstd 1.5.7. Sizes exclude the unchanged installer and VSIX.

| Host | TAR (MiB) | TAR.ZST (MiB) | Size saved | Median TAR (s) | Median TAR.ZST (s) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows, native, isolated PATH | 236.02 | 54.17 | 77.05% | 7.025 | 5.062 |
| Ubuntu 24.04.5, QEMU/WHPX, RAM filesystem | 472.17 | 77.99 | 83.48% | 2.468 | 2.246 |

Raw seconds in execution order (A = TAR, B = TAR.ZST)

- Windows ABBAAB — 8.0344, 5.0623, 7.5483, 7.0252, 6.8490, 4.8141
- Linux ABBAAB — 17.8040, 2.2584, 2.2807, 2.5901, 2.1478, 2.1003
- Linux BAABBA — 17.9052, 2.6415, 2.1755, 2.2339, 2.2340, 2.3457

The Linux median includes both boots. The first install on each fresh
guest took about 18 seconds regardless of format. The remaining five
samples per format had medians of 2.346 and 2.234 seconds. The Windows
samples overlap. These are local observations with no download time.

## Windows cold installation

Run on native x86-64 Windows with the signed rehearsal matching HEAD.

```sh
python scripts/phase68/bench_windows.py target/test-signer target/rc target/windows-cold.log --rounds 3
```

The benchmark uses a fresh prefix, temporary directory, project and runtime
and incremental caches per sample. Only System32 is on PATH. The OS file
cache is left alone. The activation timestamp is observed on the launcher's
output stream. Installation includes the final doctor check. The combined
median uses each installation plus its first successful `tn run`, excluding
`tn init` and uninstall. The command verifies output and removes the prefix
after each run. Logs report nanoseconds and the console prints seconds.

The Windows extractor overlaps decoding with file writes through a bounded
pipe. Up to three writers handle small independent files. Hard-link sources
stay ordered. The signed archive, frame, expanded digest and installed tree
are all verified before activation.

## Linux cold installation

The original signed rehearsal on Ubuntu 24.04.5 (QEMU/WHPX, 4 vCPUs,
6 GiB, RAM filesystem) took 18.113 s median across three fresh boots.
The launcher appeared after 5.225 s. The remaining 12.888 s came mostly
from Zig generating compiler-rt and the debug UBSan runtime. Repeating
the diagnostic in the same VM hides that cost.

The bundled glibc 2.28 toolchain now links the pinned runtimes in doctor
and ordinary executable builds. Compile C with the normal instrumentation
before linking. Explicit external toolchains, older SDKs, custom target
features, additional link inputs and shared builds retain Zig defaults.

The next baseline at 5481d0b measured 5.189 s through activation and
1.032 s for the first run. The largest cost was writing the expanded TAR.
On Linux a bounded local stream overlaps decoding and hashing with file
creation. The decoder still authenticates the entire download first.
The installed tree is checked before activation. A sequential path handles
small inputs and systems without a socket pair or worker thread.

Run this on each checkout with its own signed candidate. Each sample boots
a new guest with the same read-only base. The script times activation,
the remaining doctor step, the whole offline installation and the first
run of a new project. The launcher line approximates the boundary between
activation and doctor. Boot, download, PATH changes and removal are excluded.

```sh
python scripts/phase68/bench_cold.py target/test-signer target/rc VM target/cold.log --whpx --rounds 3
```

## Release boundary

The versioned installers and two VSIX files sit beside the SDK archives.
The signed verified.json inventory binds their hashes through SHA256SUMS.
Each companion also has its own detached Minisign signature for bootstrap.
The SSH tag binds the revision and checksum file. The legacy v0.0.1 pair
remains verifiable. Candidate metadata identifies the packaging revision.
Use freshly built binaries from that revision and verify the installed
version in the guests. Metadata alone cannot establish build provenance.

For an official release, rebuild the managers with the official public
keys and regenerate the packages and inventory. Repeat qualification
before publication. No script in this phase uploads assets or pushes refs.
