# Phase 64 — Release Readiness

[Plan](../plans/phase-64-release-readiness.md) · Revision 5 · Partial

## I1 — Offline distribution

The installer keeps the historical `phase63.json` name. Format 2 covers the
native compiler, OpenSSL 3.5.9 and c-ares 1.34.9, including licenses, build
metadata and sources. Use a new prefix for format 2. A nonempty prefix is
only verified, never overwritten. Compare the manifest SHA-256 with a trusted
release value kept outside the installation. A local inventory alone does
not authenticate the compiler.

Run [the installer](../../scripts/phase63/install.py) on the target platform.
The native compiler goes in `bin` and sources under `share/typednative`.
Explicit provider overrides take precedence. Without overrides, an installed
compiler resolves its own providers even if the original build tree still
exists. A development build retains checkout lookup.

### Prerequisites and reproduction

Use Python 3.9+, LLVM (Clang and llvm-ar), Perl and the platform toolchain.
Windows requires the x64 MSVC developer environment with SDK and NMake.
Linux requires glibc development headers, Make and binutils. Build tools
are host dependencies. The package supplies the third-party source inputs.
See [guest setup](../../scripts/phase63/README.md#linux-hosted-automatic-selection)
for the existing Ubuntu image and toolchain packages.

```text
python -B scripts/phase63/install.py --tn <native-tn> --out <new-prefix>
python -B scripts/phase63/install.py --verify --out <new-prefix>
python -B scripts/phase63/test_distribution.py
python -B scripts/phase63/distribution.py --tn <native-tn> --base <outside-checkout>
python -B scripts/phase63/installed.py --distribution --tn <linux-gnu-tn>
```

The native runner creates a temporary prefix, verifies a second installation,
removes inherited TN_* settings and checks the inventory after execution.
The VM runner constructs the Linux package from the same source inventory
and verifies the transport checksums before running the installed ELF.
Both use the [same example](../../scripts/phase63/distribution.tn) with
numeric loopback DNS, gzip and an authenticated encryption round trip.
The loopback case exercises linkage without external DNS traffic.

### Validation

The first build starts with an empty runtime cache on each platform.
Each mode executes before and after hiding the two providers individually.
The cache is shared across modes. Every missing-provider build must name
the missing provider and report E0803.

### I1 passed — 2026-12-21

Release compilers were built from the isolated index based on 0e8d8c72.
Windows used a disposable prefix on E: outside the checkout. Linux used the
cross-built native compiler inside Ubuntu 24.04.5 (glibc 2.39, QEMU TCG)
with the reused diskless base. Neither used a prebuilt provider.

| Host | O0 GC | O0 no GC | O2 GC | O2 no GC |
| --- | --- | --- | --- | --- |
| Windows x64 MSVC | pass | pass | pass | pass |
| Ubuntu x86-64 | pass | pass | pass | pass |

16 successful executions and 16 expected missing-provider failures. The
guest reported TN_VM_EXIT=0. The 50 Windows linker unit tests, installer
inventory and corruption test, and status checks passed. No external DNS
server, physical Linux host or fresh Windows OS image was used.

SHA-256 evidence for this run (not permanent release pins):

- Windows compiler: E596D11736E8547109646429057EE8BADC6A10C06F8CCEC74A62BF41D1E9A437
- Windows manifest: b4ce37c0504fedfc03b94058b1ace240b1278914b5626292217c587e8448fa86
- Linux compiler: 7E8CE392022A5DBB7D2BAAAAAE59BF5E96898ABC44755824FC336B1206819DA1
- Linux transport tar: aff72ca8a17925d770ee92de0688335b21ac21bac8425a12fe04a9c808aac3bd

## I2

### Gate scope and reproduction

The [runner](../../scripts/phase63/release.py) combines the four groups
described in the [reproduction instructions](../../scripts/phase63/README.md#consolidated-i1i10-release-gate).
The [workflow](../../.github/workflows/phase63-release.yml) runs on both
native hosts. The [Phase 63 matrix](phase-63.md#3-cobertura-da-especificação)
maps P63.1–9 to the suites. Experimental code retains its own status.

| Group | Evidence required |
| --- | --- |
| Public I1–I8 and I10 | All 21 driver fixtures, three layer regressions and the manual example. Isolated directories, expected output and byte-identical replay of the example. |
| Contracts | Position and diagnostic checks, HTTP and TLS regressions, independent GZip, DEFLATE, zlib, Zstandard, LZ4, USTAR and hybrid interoperability. |
| Integration I4 and I9 | Provider pins and profile selection, incompatible and invalid settings, link dependencies, cache replay and removal of imports. |
| Instrumented I2–I10 | 12 boundary, vector and ownership checks, plus two private inline-owner experiments per mode. |

Each row of the public matrix must contain the exact inventory. A missing
case, unknown fixture, duplicated result or incomplete VM shutdown fails the
guest check. A partial --only receipt identifies its group. It cannot certify
a full hosted run. Test dependencies and per-platform invocation are recorded
in the runner README.

### Local validation

Compilers and runtime exporter were built from the versioned tree at
28f00099 with the I2 scripts overlaid. Unrelated compiler and runtime edits
were excluded. Windows ran the groups separately with trusted local builds
of OpenSSL 3.5.9, checked against their pins and repackaged for this
revision. The Linux public cases used the installed compiler under Ubuntu
24.04.5 glibc 2.39, Clang 18 and diskless QEMU. The instrumented Linux
programs used the cross toolchain and the same guest base.

| Platform | O0 GC | O0 no GC | O2 GC | O2 no GC |
| --- | --- | --- | --- | --- |
| Windows x64 | 25 + 14 | 25 + 14 | 25 + 14 | 25 + 14 |
| Linux x86-64 glibc | 25 + 14 | 25 + 14 | 25 + 14 | 25 + 14 |

**Passed locally.** Each cell counts public programs plus instrumented
checks. The 200 public and 112 instrumented runs exclude cache replays,
failed attempts, diagnostics and host-only checks. Both VM runs ended with
TN_VM_EXIT=0. All four Windows receipts identify the same compiler. The
three gate self-tests cover inventory, incomplete or duplicate VM reports
and failure before publication of a success receipt.

SHA-256 identifiers for this run:

- Windows compiler: EEDA9E5A14295373A6071030680D448331F1A35B66B0A9B349400AF6DA169F8C
- Linux compiler: 00BEDE9ED50F6002DC19028FBCDB91662C0B11AC116C59FC9E23ACD24598A607
- Linux transport tar: 7056f13546d98e8b0670243b1a935ed07fc729ef68d60e1b00b84544537beb1d

Windows ran 77 expected compiler rejections and three positive controls.
Three source-checker tests and seven HTTP/TLS regression tests passed.
The manual worker benchmark stayed ignored. T8 checked seven import sets
and removal in all four Windows modes. I9 covered ten profile/pin outcomes
on Windows. The guest checked libcrypto isolation, a missing provider and
verified cache replay in each public profile. The wider Linux T8 matrix
and fresh provider builds belong to native CI. No hosted job was run here.

Earlier Windows instrumented runs saw sharing violations and unavailable
executables in the keys and standalone wipe probes. No system protection
settings changed. The release configuration uses the public provider for
standalone C checks and the fixed I10 O2 provider for IR bridge checks.
All program and runtime builds use the selected mode. A process that
actually starts is never retried. Failures remain fatal after collecting
the other independent results.

## I3 — Reproducible candidate

[Reproduction procedure](../../scripts/phase64/README.md) ·
[Tool versions](../../scripts/phase64/toolchain.json)

The candidate consolidates the pending compiler, daemon, linker, runtime,
editor, benchmark and documentation changes. The distribution build disables
provider lookup in the original checkout. Development builds retain that
fallback. Scratch paths are scoped to the checkout by the build scripts.

The gate freezes a Git commit and tree, workspace version and lockfile digest.
Two clean clones use independent Cargo outputs, remapped paths and deterministic
link and archive settings. Each pair must agree on the compiler, format 2
manifest, inventory count and whole tar. Keep verified.json with the candidate
outside the source tree. Distribution and signing remain separate steps.

Local coverage for x86-64 includes Windows MSVC and Linux GNU packages
(Zig cross link), each with 2,714 entries. The installed compilers build and
run the binary I/O probe twice on Windows and Ubuntu with separate caches.
Ubuntu glibc 2.39 under QEMU also builds the compiler twice natively from
Git archives with Rust 1.100.1 and Clang 18.1.3. The native pair is compared
separately because it uses a different linker and sysroot.

The Windows workspace run was resumed at runtime-c tls_metrics, followed by
the remaining crates and doctests. Across the run and targeted reruns,
3,147 tests passed and nine were ignored, excluding duplicate runs.
The separate tools workspace passed 157 tests. The Unix socket fixture now
fits the nested checkout within the 107-byte path limit. Two HTTPS cases
failed in the first parallel run and passed with two test threads. Windows
TLS tests now bound concurrent fixture compilations to two while leaving
network deadlines and peer execution unchanged. Diagnostics include both
peers. The default parallel run then passed all 29 active TLS tests with
five ignored. The original failures did not identify a specific transport defect.

## I4 — Platform coverage (partial)

[Platform workflow](../../.github/workflows/phase64-platform.yml) ·
[Local commands](../../scripts/phase64/README.md#phase-64-i4)

The Windows ownership driver and Linux ELF bundle share the source generators
and expected outputs. Each platform covers 21 programs across LLVM O0/O2
with GC on and off. Seven cover Shared with Mutex and RwLock, synchronous
closures, iterators and string views. Thirteen cover core.io, alloc.io and
paths. One exercises CLI watch options. Parallel Shared requests four workers.
The runner checks event order and balances counters in owned mode.

- Windows x64 passed all 33 active ownership tests. The ignored bundle
  producer ran separately. Ubuntu glibc under QEMU passed 84 executions.
- For each target, 28 negative programs in four modes exercise line-specific
  diagnostics, including generated iterator and map callback cases. The
  compiler must reject them without a binary, panic or internal diagnostic.
  The Linux-target checks run on the build host.
- A previous Zig runtime object referenced UBSan handlers. The Linux cross
  adapter now reports Zig version, ABI and sanitizer mode alongside host
  Clang. Rebuilding against the populated cache resolved the O0 string-view
  link failure in both memory modes.
- Windows passed math_fma in four modes. The same four Linux ELFs passed
  with the glibc software path. QEMU TCG with CPU max reproduced the
  [known fmaf discrepancy](math-linux.md) in O0 GC and stopped there.
  Native Linux FMA remains required.
- Windows h2spec passed 146/146 checks in each of eight combinations of
  synchronous/asynchronous servers, GC on/off and O0/O2. These are local
  runs. The previous Linux evidence is in [stdlib validation](stdlib-validation.md).

## I5 — Local candidate lifecycle passed

[Commands and recovery](../../scripts/phase64/README.md#phase-64-i5--offline-lifecycle)

The I5 packager used two clean builds of source revision `0d3547b7`.
Both builds agreed on all 2,718 files per platform, the manifest and tar.
The format 2 baseline came from `6a9d969b`. Both report compiler version
0.0.1. This validates an inventory upgrade to format 3 with two example
sources and expected outputs, not migration between compiler versions.
Each compiler binary has the same digest as its I3 counterpart.

| Target | Unsigned tar SHA-256 |
| --- | --- |
| Windows MSVC x64 | `501456524b853f22d9c3d4f6580cc0ecb9ac70d66df4197ab2e413e2ecb77a5d` |
| Linux GNU x64 | `955f770f597b8de0a9f85479a5d2908065c42b42d66f9c7aab33ce1153cc61da` |

Windows and Ubuntu 24.04.5 glibc 2.39 under QEMU ran the same installer.
The guest needed the /bin/sh link restored after offline package extraction
for Make to build OpenSSL. Each system rejected an incorrect digest,
verified the retained prefix, upgraded, removed, installed clean and removed
again. Both installations ran four examples in four LLVM modes, giving
32 successful program executions per OS. A separate test simulated a failed
publication rename and verified rollback. Use a dedicated, quiescent prefix.

Each OS also checked the 16 manual programs with reference outputs at O0
and O2. All 16 executed with GC. Eleven executed without GC. The remaining
five require managed storage (control, declarations, stdlib and structural,
E2004) or transfer a borrowed slice (calc_host, E2005). Qualification
required these exact rejections with no executable. This gives 54 executions
and 10 expected diagnostics per OS. For Linux, the DLL example used a local
.so path in a disposable copy. The two matrices overlap and are counted
separately.

## I4 follow-up — native Linux execution and hosted workflow

The [platform workflow](../../.github/workflows/phase64-platform.yml) runs
on dispatch or a push to `ci/phase64`. It requires both network matrix jobs
to pass the SHA-256-pinned h2spec 2.6.0 suite in all four server/GC combinations
per optimization. The math job checks CPU capabilities and executes a native
FMA probe before running the TypedNative fixtures.

Local qualification used compiler sources from `e7f10053`. Ubuntu 24.04.5
glibc 2.39 ran on a Ryzen 7 7800X3D through WHPX with host CPU instructions.
Cargo built the compiler and tests inside that guest. Hardware intrinsics,
libm and all four TypedNative FMA profiles passed on Linux and Windows.
The guest comparison normalized CRLF in the Git-exported reference.

Per OS and optimization, 43 network tests, seven selected TLS tests, nine
async TLS tests and one conformance driver passed. Each conformance driver
checked four complete h2spec runs (146 cases each), giving 1,168 protocol
checks per OS across O0 and O2. These counts include both memory modes.
Local runs used two test threads, while hosted network jobs use one.
Actionlint 1.7.7 checked all four workflow definitions locally.

## Remaining gates

I4 still requires hosted results for native Linux FMA, networking and HTTP/2.
No artifact was signed or published. Review those gates and authenticate
release digests independently before publishing.
