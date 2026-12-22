# Phase 64 I3 · reproduce a candidate

Run at the candidate revision from a repository with Git and Python 3.12+.
Use the exact tools in [toolchain.json](toolchain.json), including the GNU
Rust target for cross compilation. The workspace uses the checked-in lockfile.
Prepare any Cargo cache before verification. Builds run offline. Use an
unused output directory on the build volume. Do not reuse a previous report.

On Windows use an x64 Visual Studio developer shell with LLVM on PATH.
Set TN_GATE_ZIG to the absolute path of the pinned Zig executable and point
TN_VM_HOME at the existing Phase 63 Ubuntu VM cache with its offline packages.

```powershell
./scripts/build-env.ps1
py -3 -B scripts/phase64/test_reproduce.py
py -3 -B scripts/phase64/reproduce.py --rev HEAD --out target/candidate --target x86_64-pc-windows-msvc --target x86_64-unknown-linux-gnu
py -3 -B scripts/phase64/smoke.py target/candidate
py -3 -B scripts/phase64/smoke.py target/candidate --qemu
py -3 -B scripts/phase64/linux_build.py --rev HEAD --fetch
```

The last command downloads missing Linux Rust components once, verifies
their hashes and builds twice inside Ubuntu from two independent extractions
of the Git archive. Omit --fetch to require a populated cache. Each compiler
checks the binary I/O fixture and cmp compares their bytes. The guest needs
6 GiB RAM. Native Linux hosts with the pinned Rust tools can also run

```sh
python3 -B scripts/phase64/reproduce.py --rev HEAD --out target/native
python3 -B scripts/phase64/smoke.py target/native
```

The package gate uses two clean clones and separate Cargo and temporary
outputs. It verifies the provider inventory and compares compiler, manifest
and tar hashes per target. A mismatch preserves both archives for inspection.
Only a successful pair produces verified.json. Record that report alongside
the unsigned archives. It identifies the Git commit, tree, workspace version,
Cargo.lock and tools. Compare builds within one toolchain. Native Clang and
cross Zig use different system libraries and linkers.

Smoke tests check the local archive digest and build and run the same LLVM
program twice with independent runtime caches. Use only trusted local output.
The report provides no authentication. Run the general suite separately in
a clean checkout with the developer dependencies installed.

```powershell
./scripts/build-env.ps1
py -3 -B scripts/cargo_checkout.py test --locked --release --workspace --no-fail-fast
```

## Phase 64 I4

Use a new bundle directory for each run. The builder invokes the Rust
fixture producer and checks the Linux-target rejections before compiling
the 84 programs. On a native Linux host run

```sh
python3 -B scripts/test_platform_linux.py --out target/platform
sh target/platform/run.sh
```

In the Windows shell prepared for I3 run

```powershell
py -3 -B scripts/cargo_checkout.py test --locked --release -p driver --test stdlib_ownership -- --test-threads=4
py -3 -B scripts/test_platform_linux.py --tn target/release/tn.exe --target-triple x86_64-unknown-linux-gnu --zig $env:TN_GATE_ZIG --out target/platform
py -3 -B scripts/qemu_linux.py target/platform
```

Dispatch [phase64-platform.yml](../../.github/workflows/phase64-platform.yml)
on the revision being qualified or push that revision to the dedicated
`ci/phase64` branch. No repository variable is needed. The network jobs
verify the pinned h2spec 2.6.0 Linux amd64 tar before extraction and require
four successful 146-case summaries per optimization level. The Ubuntu math
job checks the FMA CPU flag, runs hardware instructions and libm after
overflow and verifies the TypedNative scalar suite in all four profiles.
Retain the run URL, SHA and individual job results before marking hosted
coverage complete.

## Phase 64 I5 · offline lifecycle

Use Python 3.12+ and a trusted copy of this repository's scripts. Format 4
includes two sources and their expected outputs under `share/typednative/examples`
and the project licenses and notices under `share/typednative/licenses`.
Formats 2 and 3 remain supported installation baselines. Read the target's `tar` and `manifest` SHA-256 values from a
separately authenticated release report. A report delivered alongside an
untrusted tar cannot establish its authenticity.

Choose a dedicated, initially absent prefix under an existing local directory
that you control. Stop users of the prefix including daemons before replacing
or removing it. The following PowerShell example assumes the current archive
and an older format 2 installation kit. The hash variables refer to their
respective entries in the trusted reports.

```powershell
$prefix = Join-Path $PWD "TypedNative SDK"
py -3 -B scripts/phase64/lifecycle.py install $prefix $oldTar --sha256 $oldTarHash
py -3 -B scripts/phase64/lifecycle.py upgrade $prefix $newTar --sha256 $newTarHash --current $oldManifestHash
& "$prefix/bin/tn.exe" --version
py -3 -B scripts/phase64/lifecycle.py remove $prefix --current $newManifestHash
```

On Linux use `python3 -B` and `bin/tn`. For a fresh installation pass
the new archive and its digest to install. The tool prints the resulting
manifest digest. It does not edit PATH or remove external caches. A changed
prefix is refused, including additional files, empty directories and links.
Check for local modifications and back them up separately before retrying.
Updates stage and verify before switching directories. The previous tree
is restored on rename failure. This requires exclusive use and is not
crash atomic. If interrupted during replacement, inspect the adjacent
`.tn-stage-*.previous` backup and verify its manifest before restoring it
to an absent prefix.

### Candidate validation

Use the I3 output directories containing verified.json and the target tars.
Keep the previous distribution outside the new output directory. I5 needs
the Ubuntu packages from I3 and four Python runtime packages listed in
qualify.py. The first --fetch downloads and checks missing packages on the
host. Subsequent runs are offline. Run the VM commands sequentially.

```powershell
py -3 -B scripts/phase64/test_lifecycle.py
py -3 -B scripts/phase64/test_reproduce.py
py -3 -B scripts/phase63/test_distribution.py
py -3 -B scripts/phase64/qualify.py $previous $candidate
py -3 -B scripts/phase64/qualify.py $previous $candidate --manual
py -3 -B scripts/phase64/qualify.py $previous $candidate --qemu --fetch
py -3 -B scripts/phase64/qualify.py $previous $candidate --qemu --manual
```

The first matrix runs the installed binary I/O and DNS, gzip and crypto
programs plus hello and archive_crypto after upgrade and after a fresh
installation. It rejects a bad digest, verifies the unchanged baseline
and checks removal twice. Both installations share one initially empty
runtime cache per OS. The separate manual matrix uses the candidate Git
revision for all 16 reference programs, building calc_lib for the host.
Managed examples must produce their expected diagnostic in no-GC mode.
