# Phase 70 · I2 unsigned distribution

**Historical build.** Use the [acc2c14 record](phase-70-i4.md) for the
corrected VSIX pair. This page preserves the original build procedure.

The [I1 run](https://github.com/TypedNative/typednative/actions/runs/51592075130)
passed all 24 jobs at `f8eb313b1d3a8c25cec02e08700e20a832da992f`.
That commit supplies all application sources, the editor and its version,
the installer trust anchors and the locked dependency graphs. The I2
packaging scripts and a pinned copy of the LGPL text are separate build
inputs. The qualification applies to this combination. A new source SHA
requires a new I1 run. These local packages have no release signatures.

## Rebuild

Use the repository root in a Windows x64 Visual Studio developer shell.
Run `./scripts/build-env.ps1`. Follow [the native build setup](phase-67.md#repeating-the-gate)
and [the pinned runtime procedure](../../scripts/phase68/README.md).
Keep caches, temporary storage and both independent checkouts on the build drive.
Use absolute paths for CARGO_HOME, RUSTUP_HOME, npm_config_cache, TN_GATE_ZIG,
TN_ZIG and AR_x86_64_unknown_linux_gnu. Both Zig variables must point to the
same 0.17.1 binary. Put the LLVM bin directory first on PATH. The reference
host used rustc and Cargo 1.100.1, MSVC linker 14.52.37032.0, LLVM 22.1.0,
Python 3.15.2 with libzstd 1.5.7, Node 26.14.0 and npm 12.2.3.

Preload the locked Cargo registry for both triples and the pinned Rust
standard library, documentation and Linux target. Populate the editor
cache once with `npm ci --ignore-scripts --no-audit` in editors/vscode.
The build uses offline Cargo and npm. Keep the following inputs under
`--inputs` (defaults to target). The scripts reject different pins.

| Relative path | Provenance |
| --- | --- |
| phase67/providers/sdk.zip | Minimal LLVM-MinGW 20261215 UCRT, checked against the upstream archive and component manifest |
| phase67/zig-linux.tar.xz | Zig 0.17.1 x86-64 Linux distribution |
| phase67/assembly/windows and phase67/assembly/linux | Reviewed OpenSSL 3.5.9 portable and Assembly profiles plus c-ares 1.34.9 for each ABI |
| phase68/cold/runtimes | Three prebuilt Zig runtime archives and index.json |

Use a fresh output directory. Only run these commands on trusted inputs.
The build executes scripts from the selected source revision.

```powershell
$rev = 'f8eb313b1d3a8c25cec02e08700e20a832da992f'
$out = 'target/phase70/qualified'
py -3 -B scripts/phase70/rebuild.py --rev $rev --out $out
py -3 -B scripts/phase70/rebuild.py --rev $rev --out $out --verify-only --expect docs/status/phase-70-i2.json
$linux = "$out/one/final/candidate/typednative-linux-x64-0.1.0.vsix"
py -3 -B scripts/phase70/vsix_linux.py $vm $linux --whpx
```

Set `$vm` to the existing Linux QEMU home containing the Phase 64 Python
packages and the Ubuntu base. Omit `--whpx` for software emulation.
`--verify-only` rechecks retained outputs and inventories without compiling.
The VM check runs the actual Linux VSIX separately. Keep only
`one/final/candidate` for the release handoff. Keep reproduced.json as
local evidence outside that directory.

## Reproducibility boundary

Two detached checkouts with different paths, independent Cargo targets,
runtime caches and editor installs generated the same eight files. We
compared both expanded archives and each file in the unsigned output.
[SHA-256 inventory and executable imports](phase-70-i2.json).
These are same-host rebuilds with fixed upstream binaries. No claim of
independent reproduction of Zig, LLVM-MinGW or the archived providers.

- Disable Git CRLF conversion in each clone. The TLS provider identity
  includes the exact SHA256SUMS bytes.
- Build tn-sdk separately from the language server. Cargo merges features
  across packages when the builds share an invocation, changing the installer.
- Cargo includes path-dependent crate identifiers for the language server's
  local dependencies outside tools. The build uses a temporary workspace
  encompassing those crates. Check the locked external packages and compare
  the normal and build dependency trees including features on both targets.
  No application sources change. Use the commit timestamp and UTC for VSCE,
  path remapping, static MSVC CRT, deterministic linking and the glibc 2.28 target.
- Rebuild the four runtime objects per platform with GC enabled and disabled
  at -O0 and -O2. Require both TLS profiles and c-ares. Recheck every TAR
  member against its manifest, including empty source files and hard links.
- Inspect PE imports for the compiler, installer, language server and bundled
  LLVM tools and DLLs. Check ELF interpreter, maximum referenced glibc
  version and required libraries. The bundled Linux Zig has no dynamic imports.
- Exercise both packaged language servers over stdio. Check document symbols,
  hover, completion and code actions. The Linux test ran under Ubuntu 24.04.5
  with glibc 2.39. These checks do not exercise an interactive VS Code desktop.

## Redistribution inventory

Keep both project licenses and THIRD_PARTY_NOTICES.md from the selected
source. The SDK includes the OpenSSL and c-ares source inventories and
checksums. Preserve the manager notices (72 Windows and 70 Linux dependency
records), Rust library copyright and license files under share/typednative/audit.
The extension packager reads the target-specific Cargo metadata and locked
npm production packages, checks license files and combines them in LICENSE.txt.

- For Windows preserve the [LLVM-MinGW notices](../../scripts/phase67/windows_notices.md),
  the exact upstream file manifest, LLVM and bundled third-party texts and
  MinGW-w64 COPYING files. Preserve runtime notices when redistributing linked
  components. Windows system DLLs remain on the user's system.
- For Linux keep Zig's LICENSE, libc++/libunwind and component notices, libc
  sources, unchanged UAPI headers with their syscall exception identifiers,
  and glibc startup sources together. The glibc LICENSES file contains
  additional notices. Include the complete [LGPL 2.1](../../scripts/phase70/LGPL-2.1.txt)
  from Ubuntu's usr/share/common-licenses/LGPL-2.1 in the hashed audit directory.
  The SDK uses the system glibc dynamically and ships no libc.so.6.
  Recheck [source and relinking terms](https://opensource.org/license/LGPL-2.1)
  before changing linkage, modifying library code or replacing source files
  with compiled objects. Retain access to the exact source revision, build
  instructions and corresponding upstream sources when publishing.
- The review covers the identified files, versions, license texts, imports
  and manifests. It provides no independent legal or security certification.
  I3 covers installation, rollback and editor discovery. I5 and I6 require
  separate authorization.

## Evidence

| Artifact | Windows x64 bytes | Linux x86-64 bytes |
| --- | ---: | ---: |
| SDK 0.0.2 (.tar.zst) | 56,972,184 | 76,653,141 |
| Installer 0.0.2 | 4,066,816 | 3,794,256 |
| Extension 0.1.0 | 6,665,977 | 6,670,676 |

The release manifest binds the installers and extensions. SHA256SUMS
covers that manifest and both compressed archives. Keep this directory
unsigned until the separate signing gate.

```yaml
spec_ref: "Phase 70 rev 1, status draft"
files_changed:
  - path: "scripts/phase70/"
    why: "Rebuild, compare and inspect the complete pair and run the Linux VSIX in QEMU."
  - path: ".gitattributes"
    why: "Preserve the exact pinned license bytes."
  - path: "docs/"
    why: "Record the I1 revision, I2 hashes, audit scope and reproduction procedure."
invariants_preserved: [source commit, locked external dependencies, trust anchors, archive format, no publication]
spec_gaps_found: []
tests_added: [artifact mismatch, role-specific imports, external CRT rejection, TAR corruption and link mismatch]
commands_run:
  - cmd: "scripts/phase70/rebuild.py --verify-only --expect docs/status/phase-70-i2.json"
    result: pass
    note: "Two clean source checkouts produced eight identical output files."
  - cmd: "check-vsix.py --smoke and scripts/phase70/vsix_linux.py --whpx"
    result: pass
    note: "Windows native and Ubuntu glibc guest. No graphical host."
  - cmd: "scripts/phase70/distribution.py"
    result: pass
    note: "49 tests, disposable signature fixtures and 23,929 references across 105 pages."
  - cmd: "scripts/phase64/test_reproduce.py"
    result: pass
    note: "Five archive and reproducibility tests."
metrics_exceeded: []
open_risks: [I3 package lifecycle, independent licensing and security review, release authorization]
```
