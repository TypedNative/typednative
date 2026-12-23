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

```sh
python scripts/phase68/rehearse.py target/test-signer
```

Build the two native managers from **target/test-signer/tools/sdk/Cargo.toml**
using a separate Cargo target directory. Keep the same locked dependencies
and release flags. Supply their paths as WIN_MANAGER and GNU_MANAGER.
Never put a rehearsal executable in a production build cache.

```sh
python scripts/phase67/standalone.py windows WIN_TN WIN_MANAGER I4.zip target/win.tar --providers WIN_PROVIDERS WIN_PIN --candidate
python scripts/phase67/standalone.py linux GNU_TN GNU_MANAGER ZIG.tar.xz target/linux.tar --providers LINUX_PROVIDERS LINUX_PIN --candidate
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
