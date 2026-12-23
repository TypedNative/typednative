# Phase 67 — Native toolchain qualification

## I1 decision

Keep MSVC as the Windows default. Advance LLVM-MinGW UCRT as the first
Windows GNU candidate for I2, with Zig cc as the cross-target candidate.
The smaller full Zig distribution and its Linux support are useful when a
single download needs multiple targets. At I1 neither candidate had been integrated
into the production driver or approved for redistribution.

## Method

Use the [probe](../../scripts/phase67/probe.py) with a local tn from the
Phase 66 tree. It retains the real C runtime from a disposable native build
with TN_KEEP_BUILD and TN_RUNTIME_CACHE=0, then emits target-specific IR
with tn check --emit-llvm. It compiles and links directly with each driver.
It compares stdout with the known answers for tests/strings/string_gc.tn
(203 with TN_GC_THRESHOLD=1) and tests/codegen/control_flow.tn (410123
with --no-gc, labelled owned). Each runs with -O0 and -O2. Different
fixtures exercise different language features, so compare within each row.
This is a smoke matrix, not an ABI or full stdlib qualification.

The timer measures wall time from process creation through native IR
compilation and linking with a prebuilt runtime object. It excludes the
frontend, program execution, installation and cold toolchain initialization.
After one warmup, each sample changes the IR source identifier and path.
All runs use -ffp-contract=off and -fno-slp-vectorize. Zig also gets -g0.
O0 probes test correctness without requiring the production debugger flags.

## Windows x64

All 12 configurations passed. Five timed samples per O2 cell. Runtime C
compilation is a separate single observation, not part of the median.

| Toolchain | GC IR + link ms | No GC ms | Runtime C ms GC / no GC | EXE bytes GC / no GC |
| --- | ---: | ---: | ---: | ---: |
| Clang 22.1.0 MSVC | 261.1 | 256.8 | 1059 / 1019 | 415232 / 400384 |
| LLVM-MinGW 20261215 UCRT, Clang 23.1.8 | 115.3 | 116.3 | 939 / 793 | 237056 / 221184 |
| Zig 0.17.1 cc, Clang 22.1.8 | 159.2 | 152.9 | 1481 / 1324 | 365056 / 351744 |

Logical bytes in local Windows installation trees, including tools for other
targets and counting hard links by path, were 3,481,992,336 for LLVM,
752,345,859 for LLVM-MinGW and 378,964,486 for Zig. The Phase 66 minimal
Clang + LLD + headers subset was 196,420,313 bytes, excluding MSVC and
Windows SDK. These are not minimum download sizes. Zig also wrote a
1,343,488-byte PDB for each O2 output, excluded from EXE bytes.

The initial MinGW runtime compile lacked FileDispositionInfoEx and
FileIdExtdDirectoryRestartInfo. Both GNU probes set _WIN32_WINNT=0x0A00
and NTDDI_VERSION=0x0A00000C to expose the Windows APIs. Qualify the
minimum OS version before adopting these defines. The drivers normalize
target triples, including the vendor and ABI version. llvm-readobj showed
AMD64 COFF binaries and UCRT imports on GNU versus only KERNEL32.dll
for the MSVC GC fixture. Size and timing differences include CRT linkage,
debug settings and compiler versions. No inference about application speed,
MSVC C++ ABI, TLS providers, exceptions, debugger or networking follows.

## Linux x86-64

All eight configurations executed on Ubuntu 24.04.5 glibc 2.39 under
QEMU TCG using the reusable base. LLVM-MinGW only targets Windows.
The Zig driver ran on Windows targeting Linux GNU (glibc 2.31) and produced
ELF binaries. Clang 18.1.3 ran inside the guest. The following O2 medians
use three samples. Do not compare their times as a speedup because the
compiler hosts differ. A native Linux head-to-head remains open.

| Compiler host | GC IR + link ms | No GC ms | ELF bytes GC / no GC |
| --- | ---: | ---: | ---: |
| Windows Zig cross | 104.0 | 101.8 | 177040 / 159024 |
| Ubuntu Clang under emulation | 622.7 | 531.0 | 175024 / 155456 |

## Reproduction

Prepare the usual x64 developer shell and scripts/build-env.ps1. Use a
trusted local Zig 0.17.1 and [LLVM-MinGW UCRT x86_64](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215)
(zip SHA-256 3a8a99a53ba23f48e8f9c41214e3170a97aeb1b0b7d9dd2eb4e2c514669a2797).
Set ZIG_GLOBAL_CACHE_DIR and ZIG_LOCAL_CACHE_DIR under target. Run serially
from the root, with environment variables pointing to the executables.

```powershell
py -3 -B scripts/phase67/probe.py --tn target/debug/tn.exe --zig $zig --mingw $mingw
py -3 -B scripts/phase67/probe.py --tn target/debug/tn.exe --zig $zig --cross-linux
py -3 -B scripts/phase67/guest.py $vm $home
```

The VM uses the existing linux-vm tool directory with phase64 Python packages
and net-gate Ubuntu packages. The home argument selects the prepared base
image directory. A native Linux host with both compilers can instead run
`python3 scripts/phase67/probe.py --tn target/debug/tn --zig /path/to/zig`.

## I2 driver integration

The [native driver policy](../../crates/link/src/toolchain.rs) resolves the
selection and effective ABI before analysis. See the [CLI guide](../../manual/12-optimizations.md#choosing-the-native-compiler-development-builds).
The default remains Clang. Explicit experimental selections fail closed for
unqualified providers, shared libraries and package C libraries. I3 must
qualify Windows GNU interoperability before relaxing those checks.

The native fingerprint covers the selected driver, executable path, size,
modification time, version output, driver arguments and target triple. The
program receipt, partitioned LLVM objects, runtime, fragments and native
provider keys incorporate it alongside their existing inputs. This is cache
invalidation metadata, not signature verification or a full sysroot digest.
The compiler runs a version probe during discovery even on warm builds.

Run the [CLI matrix](../../scripts/phase67/driver_matrix.py) with
`python -B scripts/phase67/driver_matrix.py PATH_TO_TN` on the target host.
Supply Zig 0.17.1 and, on Windows, LLVM-MinGW UCRT via PATH or the executable
overrides. Append `--full` for the four GC/optimization combinations. The
default smoke modes are O0 with GC and O2 without GC. Each test uses one
temporary project and one runtime cache for all toolchains. It checks compiler
discovery, invalid selections, explicit option precedence, build, execution
of the published executable, run via TN_TOOLCHAIN, cache separation and
reuse after returning to the default.

### Validation

- Windows x64 passed all twelve combinations of Clang 22, Zig 0.17.1 and
  LLVM-MinGW UCRT with GC on/off and O0/O2. Zig and LLVM-MinGW also ran
  the sample at O1 without GC using a fresh runtime cache, a Windows-only
  system PATH and cleared INCLUDE, LIB and LIBPATH. This tests PATH isolation
  on a developer machine, not an OS installation without developer software.
- Ubuntu 24.04.5 glibc 2.39 in QEMU ran the Linux tn binary and Linux
  compilers (Clang 18 and Zig 0.17.1) in both default smoke modes.
  All four combinations passed, including cache separation and reuse.
  Windows-to-Linux Zig compilation also produced an AMD64 ELF.
- Windows Rust tests passed for link (51), tn (50), doctor (2), cache_cli,
  cache_symbols, daemon, program_cache_same_name, target_facts and
  workspace_target (25 across the six integration suites). Clippy passed for
  driver and link with --no-deps --lib --bins and warnings denied.

## I3 Windows GNU

Run `python -B scripts/phase67/windows_abi.py target/debug/tn.exe` in an x64
developer shell with clang/clang++ on PATH, TN_ZIG pointing to Zig 0.17.1
and TN_LLVM_MINGW pointing to the x86_64 LLVM-MinGW UCRT Clang wrapper.
The test uses LLDB beside that wrapper unless TN_LLDB_EXE overrides it.

The [matrix](../../scripts/phase67/windows_abi.py) passed all 12 combinations
of MSVC Clang 22, LLVM-MinGW 23 and Zig cc, O0/O2 with debug info and GC
enabled/disabled. Six additional O2 builds without -g passed. Each driver
compiled its own C object and C++ DLL. The checks cover LLP64 widths,
nonnegative enum classification, padding and mutation through a record
pointer, a synchronous C callback back into TypedNative and an integer
status returned after a thrown exception and RAII cleanup in the DLL.

The original GNU programs emitted a libunwind missing-table diagnostic.
The LLVM backend now requests unwind tables for GNU Windows definitions,
including the synthetic entry point. This preserves nounwind contracts.
MinGW LLD emits a CodeView PDB and strips competing embedded CRT DWARF
when debugging. Zig already produces a PDB. LLDB stopped at the callback
source line and inspected x = 21 in both optimization modes. O0 additionally
checks the full callback, C caller, TypedNative wrapper and main stack.
Optimizers may inline the wrapper in O2.

MSVC remains the default. The GNU ABI key is distinct even though scalar
widths match. These tests do not permit foreign exceptions to cross
TypedNative frames, passing arbitrary C aggregates by value or mixing C++
runtimes. The I2 restrictions on shared library production, package C builds
and native providers remain. No new third-party binaries ship with the SDK.

## I4 Windows GNU companion

Local experiment for x86-64 Windows with the Universal CRT. Build from the
[upstream UCRT archive](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215)
using Python 3.12+ in a trusted checkout. The packager rejects any source ZIP
whose SHA-256 differs from the I1 pin. It reads selected files directly from
the ZIP. The output is an unsigned companion, not a replacement SDK.

```powershell
py -3 -B scripts/phase67/test_windows_audit.py
cargo rustc --locked -p driver --bin tn -- -C target-feature=+crt-static
py -3 -B scripts/phase67/windows_package.py target/phase67/llvm.zip target/phase67/tn-windows-gnu.zip
py -3 -B scripts/phase67/test_windows_package.py target/phase67/tn-windows-gnu.zip target/debug/tn.exe
```

On the build machine add --audit-imports to the Python test with llvm-readobj
on PATH. This checks the driver and all six companion PE files. The regular
MSVC debug driver imported VCRUNTIME140.dll. Link the driver CRT statically
as above to avoid requiring the Visual C++ redistributable. This command
only changes the local driver build. The companion excludes the driver.

On a fresh Windows host, bring the checkout with fixtures, the trusted local
ZIP and the matching prebuilt tn.exe. Append `--require-no-vs` to the second
command. It checks common installation paths, VS Setup records and PATH.
The test unpacks a temporary SDK, validates the inventory, launches the
compiler with only Windows system directories on PATH and clears inherited
development variables by constructing a new environment. It uses new
runtime and incremental caches. The inventory is not proof of authenticity.

For manual evaluation extract the ZIP beside a separate copy of tn.exe.
Run `tn doctor --toolchain llvm-mingw --json` then
`tn run app.tn --toolchain llvm-mingw`. An explicit TN_LLVM_MINGW override
wins. A present but incomplete companion fails instead of selecting a host
compiler. The inventory digest participates in native cache identity.
Do not modify managed SDK directories or signed releases.

| Local measurement | Full LLVM-MinGW | Companion | Reduction |
| --- | ---: | ---: | ---: |
| ZIP bytes | 190,743,735 | 55,764,169 | 70.8% |
| Logical extracted bytes | 752,345,859 | 147,869,370 | 80.3% |

Two local builds produced identical ZIP SHA-256
`aec0f75fede758b77e8c32c7baf204433581a128d9d13749629bf3615ee47e58`.
The 390 inventoried files plus manifest exclude tn.exe. The bin directory
accounts for 134,765,716 bytes. Only x64 startup objects, selected CRT and
import libraries, compiler-rt builtins, C headers, driver configuration,
Clang, LLD and their runtime DLLs are included. This is a bounded C subset.
It does not cover arbitrary Windows SDK APIs, C++ compilation, LLDB,
sanitizers, TLS or other providers excluded by I2.

### Validation evidence and limits

The Windows process-isolated matrix passed doctor, build, execution and run
at O0 and O2 with and without GC, O0 PDB checks, UDP loopback, missing
compiler and invalid override tests. The C probe used Clang -H and LLD
--verbose. It traced all 359 packaged headers and 16 linker inputs under
the bundle or temporary workspace. The header list was seeded with Clang
-M over windows_headers.c using the I2 Windows defines and pruned against
-H. Repeat this audit when updating the pinned compiler or runtime.

The strict check refused the developer host with Visual Studio installed.
It passed on a fresh x64 [Windows Server 2025 Standard Evaluation](https://www.microsoft.com/en-us/evalcenter/evaluate-windows-server-2025)
Core guest (10.0.26100.32230) installed from Microsoft media on an empty
QEMU disk with TCG, four vCPUs, 5 GiB RAM and no network adapter.
Run from the installed guest after sign-in. Python 3.13 was isolated in
a separate directory for the test harness. No MSVC, SDK or LLVM installation
was added. The guest could not locate cl, link, msbuild or VCRUNTIME140.dll
on PATH. The test passed --require-no-vs and exercised the same four
build/run configurations and header/link trace as the host. UDP loopback
and both negative discovery cases passed (exit 0). Under TCG, add
--timeout 900 to the guest test. The initial 180-second per-command limit
expired during tn run of udp_zero.tn. The native host passed at the default.
Only the harness timeout changed.
The tested local tn.exe SHA-256 was
`e31858cab3ee535435879c40b3f171481585ad75f98c2f2cedca541a31aa04ac`.
This qualifies the companion with the static-CRT driver on Server Core.
Windows desktop editions and the published SDK were not tested here.

### License audit and distribution decision

- Retain LLVM LICENSE.TXT, including the LLVM exceptions and legacy terms,
  plus individual header notices. See the [LLVM policy](https://llvm.org/docs/DeveloperPolicy.html)
  and [Apache 2.0 section 4](https://www.apache.org/licenses/LICENSE-2.0).
- Preserve all five MinGW-w64 COPYING files, covering ZPL 2.1 and component
  notices including winpthreads and linked runtime code. Review
  COPYING.MinGW-w64-runtime.txt when packaging resulting applications.
  Full-distribution notices also discuss GCC, GNU binutils, profiler,
  DirectX and DDK components. These are not selected for this subset.
- Exclude MinGW include/stdarg.h, a GCC-derived header with a specific
  exception, and the redundant include/stddef.h. Clang supplies both from
  its resource directory. No MSVC or Windows SDK files are copied.
- The [notice index](../../scripts/phase67/windows_notices.md) and manifest
  ship with THIRD_PARTY.txt. Its digest covers the [notice collection](../../scripts/phase67/windows_licenses.txt).
  Keep these files together.

### Static dependency audit

Reviewed the [cross build](https://github.com/mstorsjo/llvm-mingw/blob/75e3a85a31b8375785d5a8b1656b3c5bf1c5144a/Dockerfile.cross),
[LLVM recipe](https://github.com/mstorsjo/llvm-mingw/blob/75e3a85a31b8375785d5a8b1656b3c5bf1c5144a/build-llvm.sh)
and [C++ runtime recipe](https://github.com/mstorsjo/llvm-mingw/blob/75e3a85a31b8375785d5a8b1656b3c5bf1c5144a/build-libcxx.sh).
Clang reports LLVM 23.1.8 at the revision recorded in THIRD_PARTY.txt.
The [Support source list](https://github.com/llvm/llvm-project/blob/8bd1f7f0e77138b8a5a310dd1d74e74510aa32a3/llvm/lib/Support/CMakeLists.txt)
and DLL symbols supplement the PE import audit.

| File | Evidence and disposition |
| --- | --- |
| libLLVM-23.dll | BLAKE3, regex, xxHash, SipHash and UTF conversion symbols. Include CC0, BSD, Unicode and accompanying Support notices. Diagnostics indicate disabled zlib, zstd and libxml2 support. |
| libclang-cpp.dll | Clang code generation, imports LLVM and libc++. Include Clang and LLVM terms. |
| libc++.dll | Static ABI library enabled, __cxa_throw present, imports libunwind. Include libc++abi and libc++ terms including Ryu attribution. |
| libunwind.dll | Exports _Unwind_RaiseException, only system imports. Include libunwind terms. |

The archive digest pins the reviewed build. Marker tests guard assumptions
about these four DLLs. Neither strings nor PE imports reconstruct every
linked object. No upstream linker map was available. Recheck sources,
notices, imports and markers before changing the pin. This local test does
not authorize signing or public redistribution.

## I5 Linux libc matrix

The experimental Zig path pins x86-64 GNU output to glibc 2.28, matching
the distribution linker. With Zig 0.17.1 the previous unversioned target
required GLIBC_2.29 for a basic program. The reference executable failed
the new ELF check. The normal Clang path still uses its configured sysroot.

The Linux musl target has a distinct ABI key with LP64 widths. The native
musl driver uses Rust's self-contained static startup objects and rust-lld.
Passing the same objects to Zig cc -static duplicated _start and _start_c.
Applications built with Zig for musl link dynamically so they exercise the
guest libc. A static driver alone cannot establish that compatibility.

| Guest userspace | Executions | Native IR checks |
| --- | ---: | ---: |
| Debian glibc 2.28 | 12 | 4 |
| Debian glibc 2.31 | 12 | 4 |
| Debian glibc 2.36 | 12 | 4 |
| Ubuntu glibc 2.39 | 12 | 4 |
| Alpine musl 1.2.5 | 12 | 4 |

[Host harness](../../scripts/phase67/linux_libc.py) and
[guest checks](../../scripts/phase67/linux_libc.sh). Use a prepared
linux-vm as in I1 with the Alpine 3.23.2 minirootfs, llvm-readelf on PATH,
Zig 0.17.1 and both Linux Rust targets installed. From the checkout on
Windows, with TN_ZIG set to the absolute executable path, run

```powershell
./scripts/build-env.ps1
$vm = (Resolve-Path target/tls-toolchain/linux-vm).Path
$env:TN_GATE_ZIG = $env:TN_ZIG
rustc --edition=2021 scripts/phase64/gnu_link.rs -o target/gnu_link.exe
$env:CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER = (Resolve-Path target/gnu_link.exe).Path
cargo build --locked -p driver --bin tn
cargo build --locked -p driver --bin tn --target x86_64-unknown-linux-gnu
cargo rustc --locked -p driver --bin tn --target x86_64-unknown-linux-musl -- -C linker=rust-lld -C linker-flavor=ld.lld
py -3 -B scripts/phase67/linux_libc.py $vm target/debug/tn.exe
```

The first run caches three SHA-256 pinned libc6 packages in target/phase67/libc.
It extracts them only inside the guest. The Alpine loader is read from the
existing verified archive. No packages are installed on the host. One
network-disabled QEMU boot reuses the Ubuntu base and Linux 6.18.60 kernel.
Debian and Alpine use minimal chroots, not independent OS installations.

The host cross-compiles 24 applications. The same 12 GNU files run unchanged
on all four glibc versions. Each environment checks GC and --no-gc at O0
and O2 against the repository's expected output for control flow, pooled
parallel reduction and strings. The GC case stresses collection and the
no-GC case uses an owned UTF-8 string. Each native driver also checks and
emits LLVM IR with its default host triple in all four modes.
The matrix covers x86-64 user-space compatibility. It does not establish
a kernel minimum, native linking inside every chroot, or compatibility
of arbitrary foreign libraries and optional providers.

## I6 Precompiled runtime and providers

The opt-in companion is produced on a trusted build machine. Clang targets
the local Windows x64 MSVC or Linux x64 glibc toolchain. The portable
OpenSSL profile covers TLS and crypto. c-ares covers explicit DNS. The
experimental LLVM-MinGW and Zig drivers remain runtime-only for this
increment. The package does not change the default compiler, bypass the
installed source inventory or replace the SDK. Keep the source packages
and licenses installed. This is a local distribution experiment.

### Produce and consume

Use Python 3.12+ and an up-to-date tn. Run the following from the checkout
on Windows with the regular provider build tools (including Perl and make).
Use a fresh output directory. The build environment can reuse trusted
native caches. The producer executes each native fixture and expects
stdout to be "ok". Add fixtures to cover additional runtime fragments.

```powershell
./scripts/build-env.ps1
$env:TN_TLS_PROFILE = 'portable'
py -3 -B scripts/phase67/native_pack.py target/debug/tn.exe target/phase67/local-pack scripts/phase67/runtime.tn scripts/phase63/distribution.tn
```

For Linux use the native tn binary and python3. The optional --tls argument
points to a directory containing matching independently pinned Phase 63
bundles for both optimization levels. Without it OpenSSL builds from the
normal offline sources. Choose --driver llvm-mingw for the Windows GNU
runtime, or --driver zig --target x86_64-unknown-linux-musl for a cross
runtime. Pass only runtime.tn in these cases. Cross builds check that
linking succeeds and require separate target execution.

Set TN_NATIVE_DIR to the absolute installed companion directory and
TN_NATIVE_SHA256 to the digest printed by the trusted producer. Supply
that digest independently of the directory. TN_NATIVE_LOG=1 reports hits
and misses. TN_NATIVE_RECORD is internal to staging. No environment
changes are needed for conventional source builds.

- The producer records the actual runtime and fragment inputs for GC and
  no-GC at O0 and O2. Equal objects share one entry. The key includes
  target, compiler family and version, driver flags, CPU features, PIC
  policy, source identity and provider fingerprints. Host-specific native
  CPU tuning is excluded. Zig object names preserve the required .o suffix.
- The source-validated TLS and DNS plans select matching archives and
  headers. The pinned index covers SHA-256 of each object and complete
  provider tree. An absent variant compiles normally. An invalid pin,
  changed file or missing indexed object is an error. Read-only package
  files stay separate from the writable runtime and project caches.
- The provider archives are shared across memory modes. Assembly and
  portable OpenSSL have distinct keys. Explicit TN_TLS_PREBUILT_DIR
  keeps precedence. An unrecognized source combination can still need
  the local native tools. TN_RUNTIME_CACHE=0 bypasses runtime object reuse.
- No signed SDK or provider license inventory is changed by this test.
  Before redistribution, integrate the companion and its digest into
  the signed distribution and recheck third-party notices in I10.

### Measurements

Windows x64, local dev tn, Clang, fresh runtime and incremental directories.
The [paired benchmark](../../scripts/phase67/bench_native.py) alternates
source and companion order and verifies each executable. Use
`python scripts/phase67/bench_native.py TN PACK PIN --samples 3`.
Medians in seconds for runtime.tn, excluding program execution:

| Mode | Source | Companion | Reduction |
| --- | ---: | ---: | ---: |
| O0 GC | 1.1323 | 0.6132 | 45.8% |
| O0 no GC | 1.0786 | 0.6012 | 44.3% |
| O2 GC | 1.6885 | 0.5404 | 68.0% |
| O2 no GC | 1.5279 | 0.5193 | 66.0% |

For scripts/phase63/distribution.tn with GC, one cold end-to-end build
per level including offline OpenSSL and c-ares preparation took 368.81 s
at O0 and 367.24 s at O2 before I6. With the companion the same commands
took 14.93 s and 13.54 s. Each executable printed ok. These observations
include concurrent machine load. They illustrate first-use cost only.
Precompilation moves the initial native builds to the producer. Existing
warm caches already avoid most of this work. The Windows companion
contained 22 objects and four provider directories, 94,920,932 bytes
uncompressed including the index. No archives were committed.

### Repeating the Linux checks

Use the I5 VM directory, the GNU tn and compatible pinned OpenSSL builds
(Phase 63 provider.py). The Linux guest uses Clang 18 and a native Python
interpreter from the existing offline packages. Its test pack lives in RAM.
In this run the same previously built portable OpenSSL 3.5.9 archives
(optimized for glibc 2.39 at O2) supplied both TLS configurations. The
runtime, bridges and c-ares were built separately for O0 and O2. This
does not establish the I5 glibc 2.28 floor for these optional providers.

```text
python scripts/phase67/native_linux.py VM GNU_TN TLS_BUNDLES
python scripts/phase67/native_pack.py TN zig-gnu scripts/phase67/runtime.tn --driver zig --target x86_64-unknown-linux-gnu
python scripts/phase67/native_pack.py TN zig-musl scripts/phase67/runtime.tn --driver zig --target x86_64-unknown-linux-musl
python scripts/phase67/native_cross.py VM TN --gnu zig-gnu GNU_PIN --musl zig-musl MUSL_PIN
```

The native test loads the installed source bundles and builds both fixtures
in all four modes. For each replay the writable caches start empty and
the OpenSSL build tools point at missing files. The Zig test uses the
ELF checks and isolated loaders from I5. Its inputs are the pins printed
by the preceding commands. Both tests reuse the same base image in sequence.

The table shows distribution.tn wall seconds per build, one sample in each
mode with the compiler built using Cargo release opt-level 1. Preparation
starts with pinned OpenSSL and includes recording the companion inputs.
The first build per optimization level (GC) prepares c-ares and the common
fragments. The no-GC row already benefits from that cache. The replay
uses a fresh project and runtime cache each time. QEMU TCG timings should
only be compared within the guest.

| System | Mode | Preparation | Replay |
| --- | --- | ---: | ---: |
| Windows MSVC | O0 GC | 35.63 | 3.68 |
| Windows MSVC | O0 no GC | 3.78 | 3.32 |
| Windows MSVC | O2 GC | 45.29 | 3.35 |
| Windows MSVC | O2 no GC | 3.21 | 3.00 |
| Ubuntu glibc | O0 GC | 144.81 | 29.40 |
| Ubuntu glibc | O0 no GC | 32.75 | 30.17 |
| Ubuntu glibc | O2 GC | 383.22 | 31.51 |
| Ubuntu glibc | O2 no GC | 33.53 | 30.43 |

Both native gates passed eight replay builds and executions each. The
cross runtime gate passed twenty executions (four modes under each of
the five libc environments). LLVM-MinGW passed the four Windows GNU
runtime checks. The Windows tests also exercised TLS configuration,
DNS cancellation, rejected a bad manifest pin and verified local
compilation for native CPU tuning.

## I7 installed native SDK

The release builder accepts one independently pinned I6 directory per
selected target. The input pin comes from the trusted producer. Pass the
same directory and pin to both rebuilds. Omit the option for a source-only
SDK. For local qualification use the compiler built with TN_DISTRIBUTION=1
and the same Clang version as the pack producer.

~~~text
python scripts/phase64/reproduce.py --target TARGET --native TARGET DIRECTORY SHA256 --out NEW_DIRECTORY
python scripts/phase65/sdk.py --native DIRECTORY SHA256 --out NEW_DIRECTORY
python scripts/phase67/sdk_native.py TN DIRECTORY SHA256
python scripts/phase67/native_linux.py VM GNU_TN TLS_BUNDLES --sdk
~~~

The packager checks the index, objects and complete provider trees before
accepting the archive. Format 5 adds every native file, including the index,
to the canonical phase63.json inventory. Its digest is covered by the existing
release verification process. Source-only inventories retain their previous
format. Upgrade older installer scripts before consuming format 5.

The installed compiler finds share/typednative/native relative to bin/tn.
No shell setup is required. Explicit TN_NATIVE_DIR and TN_NATIVE_SHA256
still select a separate companion. Recording bypasses automatic discovery.
Each lookup checks the index against the installed manifest and the selected
artifact against the index. Keep the installed SDK and its manifest in a
trusted location. The linker does not authenticate release signatures itself.
An unavailable variant uses the normal source path. A digest mismatch
aborts the build.

The clean-prefix gate installs the real tar through the lifecycle installer,
checks its manifest against the package report, builds and runs two programs
in all four modes, verifies the installed tree again and removes the prefix.
It clears inherited TN_* settings, sets unavailable Perl and make paths,
and uses empty project and runtime caches for each build. The gate requires
object hits with no object misses and both provider hits for distribution.tn.
That fixture exercises loopback DNS, gzip and authenticated encryption.

This is local qualification. It keeps the I6 ABI and OpenSSL limitations.
The native compiler, platform headers and linker are still required.
Windows uses a new prefix on the MSVC host. Linux uses the reusable Ubuntu
24.04 glibc 2.39 QEMU image. Neither gate publishes third-party binaries.

| Installed target | Runtime | DNS, gzip and crypto | Verify and remove |
| --- | ---: | ---: | --- |
| Windows x86-64 MSVC | 4/4 | 4/4 | passed |
| Ubuntu x86-64 GNU | 4/4 | 4/4 | passed |

Both archives contained 3,468 files each. The matrix used O0 and O2 with
GC enabled and disabled. Separate installer tests used disposable signing
keys to check upgrade, rollback on an inconsistent object, and preservation
of a locally modified installation.

## I8 native component deduplication

The SDK builder works on one target and one pinned I6 pack per invocation.
I6 variant keys already include the ABI, compiler identity, flags, CPU
features, optimization and source fingerprint. The sharing table lives
only for that invocation. It groups files by provider family, relative
member path and SHA-256. Standalone objects use their own family. Equal
headers in different profiles remain separate. Mutable build caches,
different SDK installations and different packs never share inodes.

The first matching member is stored normally. Subsequent copies use GNU
tar hard links. All logical paths retain their SHA-256 in format 5, so
compilers and installed inventories are unchanged. Use the updated
installer for deduplicated archives. It resolves only backward links to
earlier regular native files in the same component slot and rejects chains,
symlinks and links outside the pack. On volumes without hard links it
copies the verified content instead. This preserves archive savings but
loses the corresponding installed space savings. As with I7 the complete
staged inventory must pass verification before activation.

Run the I7 SDK gates to reproduce the comparison. The same inputs also
feed an uncompressed I7 GNU tar writer backed by a byte counter, avoiding
a second archive on disk. Installed payload is the sum of regular file
lengths, first per logical path and then once per device and inode.
This excludes filesystem metadata, block rounding and compression.

| Platform and measure | I7 bytes | I8 bytes | Saved |
| --- | ---: | ---: | ---: |
| Windows MSVC tar | 167,342,080 | 164,536,320 | 1.68% |
| Windows MSVC installed payload | 163,896,020 | 160,823,689 | 1.87% |
| Ubuntu glibc tar | 107,847,680 | 93,900,800 | 12.93% |
| Ubuntu glibc installed payload | 104,397,880 | 90,180,686 | 13.62% |

Of 3,468 files on each platform, 356 Windows and 359 Linux paths reused
another file. Windows had separate OpenSSL libraries for each optimization
level. The I6 Linux fixture reused the same portable O2 OpenSSL build
for both levels, which explains the larger saving. Different provider
builds can give different results. Both clean installs passed eight builds
and executions each (two fixtures, O0/O2, GC on/off), full verification
and removal. The Linux run used the shared Ubuntu QEMU base.

## I9 native SDK manager

The installer and version launcher are now the same Rust executable,
built in the tools workspace. The compiler workspace stays independent.
The install scripts look beside themselves, then in tools/target/release.
The manager downloads over HTTPS with rustls and embeds the two public
keys from scripts/phase65. It checks prehashed Minisign signatures and
the SSH signature in the git namespace, including the tag name, revision
and checksum digest. It authenticates the report, target archive and
complete manifest before testing the compiler version or activating it.
Offline installs require the raw signed vX.Y.Z.tag next to the release
files. No Git checkout is consulted at runtime.

The new manager receipt uses format 3. Migration verifies the previous
single-SDK or format 2 installation, stages the version directories and
optional local Clang and replaces the old launcher. An installer lock,
same-volume staging, atomic version selection and restoration on failed
replacement protect the previous installation. Explicit rollback uses
tn sdk use X.Y.Z. Downgrades through update remain blocked. Project pins
and +X.Y.Z continue to override global selection. See the
[installation guide](../../scripts/phase66/README.md).

The public v0.0.1 SDK does not ship the manager. Build it from a trusted
checkout or use a separately trusted native executable. The compiler
requirements for producing native programs still apply. I10 must review
the new dependency licenses and bootstrap distribution before publication.

~~~text
cargo build --locked --release --manifest-path tools/Cargo.toml -p tn-sdk --target-dir tools/target
cargo test --locked --release --manifest-path tools/Cargo.toml -p tn-sdk
python scripts/phase67/test_manager.py MANAGER OFFLINE_DIR
python scripts/phase67/sdk_manager_linux.py VM GNU_MANAGER OFFLINE_DIR
~~~

The test host prepares release inputs and launches QEMU. The installed
manager never invokes Python, Git, Minisign or ssh-keygen. Use the signed
v0.0.1 metadata and the target archive from that release. For a Windows
cross build the Phase 64 gnu_link adapter can also serve as
CC_x86_64_unknown_linux_gnu for ring with llvm-ar as the archiver.
The local release builds used opt-level 1 and stripped symbols.

| Target | Manager bytes | Signed install | O0 GC / owned | O2 GC / owned |
| --- | ---: | --- | --- | --- |
| Windows x64 MSVC | 3,257,344 | online and offline | 2/2 | 2/2 |
| Ubuntu 24.04 glibc 2.39 QEMU | 3,488,736 | offline | 2/2 | 2/2 |

Both gates used the published compiler and exercised migration from
reconstructed single-SDK and versioned receipts, doctor, signature
rejection and removal. Linux also checked profile cleanup. Windows used
isolated prefixes with --no-path and an inactive 0.0.0 fixture to test
selection, rollback and update to the only published version. The fixture
was never executed. Unit tests cover failed activation, exclusive selection
and the I8 native hard-link restrictions. The Windows build imports
VCRUNTIME140.dll. The Linux manager uses the system glibc loader.

## I10 standalone qualification

Local x86-64 SDKs use a `bin/native/<abi>/default` marker. Explicit
`--toolchain` and `TN_TOOLCHAIN` selections take priority. Unmarked installs
keep their previous defaults. The toolchain manifest participates in the cache
identity. Format 6 keeps the toolchain and audit files in the verified inventory.
The native manager ships separately with its own digest.

| Clean guest | Bundled toolchain | Build and execute | Run | Final TAR bytes |
| --- | --- | --- | --- | ---: |
| [Windows Server 2025 Evaluation](https://www.microsoft.com/en-us/evalcenter/download-windows-server-2025) Core, QEMU WHPX | I4 LLVM-MinGW UCRT | 4/4 | 4/4 | 221665280 |
| Ubuntu Base 24.04.5, glibc 2.39, QEMU TCG | [Zig 0.17.1](https://ziglang.org/download/index.json), GNU 2.28 | 4/4 | 4/4 | 463800320 |

Each guest ran `tn-sdk --help` and `tn doctor --json` and checked the exact
output of the runtime example with GC and without GC at -O0 and -O2. The SDK
path included a space. No developer tools were installed. Windows compares
bytes because the example emits no trailing newline. The separate I9 signed
0.0.1 manager regression passed all four modes on both platforms.

After the guest runs, nested ring notices were added. A per-entry comparison
confirmed identical code, modes and payloads apart from manager notices,
component inventory and the derived integrity manifest. Final TAR SHA-256

- Windows `4a2e771689bdca925f96efcb49a4531eaa8c1e6895abf70a18c6b789d83b0317`
- Linux `6d36be2e5fefa91da9e8c5ac61607b9616627389576a4e69bd5e0218da4d7cab`

### Dependency review

The initial OSV run matched four advisories across crypto-bigint, rsa and
curve25519-dalek. Only the latter was active in the manager graph. Updating
ssh-key from 0.6.7 to 0.7.1 brought in curve25519-dalek 5.1.0. The Phase 65
scan of 353 coordinates then reported zero unresolved matches. The existing
LibYAML emitter exception still applies. This scan does not cover arbitrary
prebuilt binaries.

The audit verifies locked crate archives and license expressions for the
manager's normal dependency graphs (72 external packages on Windows, 70 on
Linux), preserves project and vendor notices, and includes Rust library
attribution, ring notices and [CDLA terms](https://cdla.dev/permissive-2-0/)
for webpki-roots. See `share/typednative/audit/` inside each SDK. Windows
retains the I4 [LLVM](https://llvm.org/docs/DeveloperPolicy.html) and MinGW
notices and checks PE imports including the driver and manager. Linux checks
ELF dependencies and symbol versions, requires a static Zig executable and
preserves upstream licenses including glibc, musl, MinGW, libc++ and unwind.

### Standalone static providers

The follow-up packages portable OpenSSL 3.5.9 and c-ares 1.34.9 as two
verified native entries per SDK. Each entry is keyed by ABI and the pinned
source inventory. The native index pins the complete tree of headers and
archives. One optimized library set serves both GC modes and optimization
levels. The SDK still includes sources and notices. Unmarked Clang installs
retain the original provider discovery and build logic.

The Windows UCRT companion now includes the Crypt32 and IP Helper import
libraries. The ZIP runtime initializes OBJECT_ATTRIBUTES by field name so
MinGW's explicit padding cannot shift the handle and name. On Linux the
c-ares build uses getrandom on the glibc 2.28 baseline. Provider packaging
strips Linux debug sections and rejects local build paths in archives.

Both clean x86-64 guests passed the final archives with GC and without GC
at -O0 and -O2. Each run checked the core build and run commands, A and
AAAA queries to a local UDP responder, authenticated encryption round-trip,
client-certificate rejection, mutual TLS, data exchange, resumption and
a fresh server configuration. The test CA and fixed verification time come
from the existing TLS fixtures. No public network or system trust store
was exercised. The Windows compiler rejected a Linux provider pack (E0702).

| Final SDK | Modes | TAR bytes | SHA-256 |
| --- | ---: | ---: | --- |
| Windows Server 2025 Core | 4/4 | 234229760 | 5e366c0c64e9840b77d2a4cc99a066f2a3677ff9f4ca5a0f50d0ed617b2a6641 |
| Ubuntu Base 24.04.5 | 4/4 | 479047680 | 0fdb9f4c94b142daefac5f4ab43d77e5d36c8d4b336154d339098d1a9855f77e |

### Standalone OpenSSL profiles

Each standalone SDK now carries one c-ares provider and both portable and
assembly-enabled OpenSSL 3.5.9. The assembly build uses the same pinned sources
and options except for removing no-asm. No assembler is needed at application
build time. Both header sets and archive trees have independent SHA-256 pins.

TN_TLS_PROFILE defaults to auto. For native x86-64 with AES, PCLMULQDQ and
AVX2 available, the driver prefers tls-asm. A generic or other explicitly
named CPU, relevant disabled target features or a missing optional assembly
entry select tls-portable. Explicit asm and portable requests require that
exact profile. Corrupt entries and header/profile mismatches are errors.
TN_NATIVE_LOG=1 reports the selected entry. These are compiler-time choices.
OpenSSL retains its own runtime CPU dispatch.

The installed SDK passed mutual TLS, resumption, crypto and loopback DNS for
both profiles at -O0 and -O2, with and without GC (8 configurations per OS).
Windows ran on the native host with isolated PATH, SDK directories and caches.
Linux used Ubuntu Base 24.04.5 under QEMU WHPX. Auto selected assembly on
both machines. Windows also exercised a generic target, an older portable-only
index, a missing forced assembly entry and a corrupted assembly entry.

The benchmark uses std.crypto AES-256-GCM at -O2. Each sample encrypts and
decrypts 512 messages of 16 KiB (8 MiB of plaintext). Times include allocations
and authenticated opening. They exclude key setup and one warmup batch.
The table reports median elapsed milliseconds over nine batches.

| Platform | Memory | Portable | Assembly | Speedup |
| --- | --- | ---: | ---: | ---: |
| Windows | GC | 112.07 | 13.38 | 8.38x |
| Windows | no GC | 107.03 | 6.53 | 16.39x |
| Linux VM | GC | 151.36 | 9.19 | 16.47x |
| Linux VM | no GC | 150.60 | 9.11 | 16.52x |

A separate Windows run after the VM stopped measured 8.57x and 15.21x.
Compare within each environment. These timings do not measure TLS handshakes.

| SDK | Portable TAR bytes | Dual-profile TAR bytes | Dual-profile SHA-256 |
| --- | ---: | ---: | --- |
| Windows | 234229760 | 247480320 | b2bee89b45227139d8aecec40ea6bd54233f98793cde8a3f974209083fbc8958 |
| Linux | 479047680 | 495104000 | f6a231924d49c104b6d6396957339632ff32dc8069219b7ba2c9c5981e3b5f10 |

### TLS 1.3 loopback benchmark

The SDK archives above were measured on a Ryzen 7 7800X3D. Windows ran
natively with an isolated toolchain PATH. Ubuntu Base 24.04.5 ran in QEMU
WHPX with four virtual CPUs. Compare profiles within each row. The results
include scheduling, socket I/O and the TypeNative TLS wrapper. They are
neither WAN latency nor a direct measure of the underlying cipher.

Portable → assembly. The multiplier is portable time divided by assembly
time for latency and assembly rate divided by portable rate for throughput.

| Host | Opt | Memory | Full µs | Resumed µs | Payload MiB/s |
| --- | --- | --- | ---: | ---: | ---: |
| Windows | -O0 | GC | 3409.2 → 875.9 (3.89×) | 2222.8 → 694.5 (3.20×) | 59.87 → 150.22 (2.51×) |
| Windows | -O0 | no GC | 3398.2 → 872.2 (3.90×) | 2237.5 → 674.2 (3.32×) | 61.12 → 161.97 (2.65×) |
| Windows | -O2 | GC | 3308.9 → 793.2 (4.17×) | 2126.7 → 616.1 (3.45×) | 79.32 → 371.3 (4.68×) |
| Windows | -O2 | no GC | 3265.5 → 802.3 (4.07×) | 2107.3 → 604.3 (3.49×) | 84.32 → 495.2 (5.87×) |
| Linux | -O0 | GC | 4473.5 → 936.8 (4.78×) | 2819.3 → 693.3 (4.07×) | 42.32 → 106.33 (2.51×) |
| Linux | -O0 | no GC | 4365.1 → 835.9 (5.22×) | 2820.3 → 647.4 (4.36×) | 43.18 → 112.27 (2.60×) |
| Linux | -O2 | GC | 4310.8 → 715 (6.03×) | 2655.1 → 539.6 (4.92×) | 58.41 → 524.18 (8.97×) |
| Linux | -O2 | no GC | 4203.3 → 711.6 (5.91×) | 2628.1 → 537 (4.89×) | 58.6 → 556.72 (9.50×) |

Both endpoints used the same program, SDK and forced profile, verified in
the build log. The client validated the offline server certificate at the
fixture time. TLS 1.3 used TLS_AES_128_GCM_SHA256, TCP_NODELAY and a new
loopback connection for each handshake. Timing covers the client handshake
call after TCP connect. It excludes compilation, process startup, config
construction, application data and shutdown. A fresh client configuration
starts each pair. The client reads the reply to process the ticket and
reuses that configuration on the second connection. Both endpoints check
session_reused on every connection. A missing resumption fails the run.

Each of three trials per profile drops five warmup pairs and measures 25
full/resumed pairs. The final resumed stream carries ten 4 MiB batches
in writes of up to 16 KiB. Timing includes an application acknowledgment
after the server reads the entire batch. The first batch is discarded.
Report the median of trial medians, reversing profile order in trial two.
The largest Windows assembly throughput difference between memory modes
was at -O2. All three GC trials were between 370 and 375 MiB/s and all
three without GC between 486 and 502 MiB/s. This does not isolate GC time.

Reproduce from the repository root with a writable log directory.
Omit launch options to summarize a saved log.

```
python scripts/phase67/bench_tls.py windows.log --windows SDK/bin/tn.exe
python scripts/phase67/bench_tls.py linux.log --vm VM --archive LINUX.tar --manager GNU_MANAGER --whpx
python scripts/phase67/bench_tls.py linux.log
```

### Windows TLS buffer reuse

The original Windows -O2 assembly run measured 33.4% higher throughput
without GC. A fresh run with the old SDK reproduced the gap at 363.0 vs
491.6 MiB/s. The pump allocated and initialized two 16 KiB arrays on
every operation. Input is consumed synchronously by the native feed and
output is drained before the next read. The sync and async streams now
keep one reusable 16 KiB ciphertext buffer each. This costs 16 KiB of
retained capacity per live stream plus a small ownership slot. The pump
takes the buffer out of that slot while borrowing the stream exclusively.
Abandoning an active async operation leaves the stream poisoned and
releases the in-flight buffer with its task.

Same full loopback matrix as above, on Windows with the same providers
and a rebuilt compiler. Timings below exclude all profiling counters.

| Optimization | Memory | Portable MiB/s before → after | Assembly MiB/s before → after |
| --- | --- | ---: | ---: |
| -O0 | GC | 59.87 → 83.98 | 150.22 → 573.95 |
| -O0 | no GC | 61.12 → 86.00 | 161.97 → 570.53 |
| -O2 | GC | 79.32 → 84.89 | 371.30 → 597.83 |
| -O2 | no GC | 84.32 → 85.81 | 495.20 → 601.81 |

The -O2 assembly difference fell to 0.7%. Two additional three-trial
runs after the change measured 570.9 vs 571.5 and 595.8 vs 608.7 MiB/s.
Treat small differences as run variability.

Separate instrumented runs below cover the nine 4 MiB batches after
warmup. Each cell is the median of three client-plus-server totals.

| Counter | GC before | GC after | No GC before | No GC after |
| --- | ---: | ---: | ---: | ---: |
| Runtime allocations | 100806 | 93744 | 103050 | 93420 |
| Requested bytes | 182692653 | 30960945 | 183347901 | 30866337 |
| Requests of 16384 bytes | 9252 | 0 | 9252 | 0 |
| TLS bridge copies and moves | 34677 | 34677 | 34677 | 34678 |
| Bytes copied or moved | 273181984 | 267295786 | 267127848 | 268182056 |
| Collection cycles | 152 | 2 | 0 | 0 |
| Total collector time (ms) | 10.849 | 0.345 | 0 | 0 |

The largest measured allocation source accounted for 144.56 MiB per
36 MiB transferred. GC time includes safepoint, tracing and restart.
The two processes can overlap, so the sum cannot be subtracted directly
from elapsed time. Collection alone does not account for the gain.
Reuse also avoids repeated allocation and initialization without GC.
The amount copied depends on TCP segmentation and remained similar.

Run the following with Rust available on the Windows benchmark host.
Use a fresh work directory per run. Omit --check for the old SDK.
The adapter instruments only benchmark runtime and TLS translation units.
It counts the runtime allocation sites and nonempty memcpy/memmove calls
in the TLS bridge, excluding OpenSSL internals, compiler-generated copies,
zeroing and kernel activity. Each bulk_stats row lists allocation count,
requested bytes, 16 KiB count, copy count, copied bytes, GC cycles and GC
nanoseconds for the indicated endpoint. The profile script also measures
throughput with a separate uninstrumented executable.

```
python scripts/phase67/profile_tls.py SDK/bin/tn.exe target/tls-profile --check
```

### Linux TLS buffer reuse

The same synchronous loopback benchmark ran on Ubuntu 24.04.5 with
glibc 2.39 under QEMU/WHPX (four vCPUs and 6 GiB). The baseline used
the pre-reuse Linux SDK from the assembly gate. The second SDK used
9d0fbdc with the same manager, Zig and OpenSSL providers. Each VM ran
separately. The table reports medians of three trial medians without
profiling. The async tests below cover correctness only.

| Optimization | Memory | Provider | Full µs before → after | Resumed µs before → after | MiB/s before → after |
| --- | --- | --- | ---: | ---: | ---: |
| -O0 | GC | Portable | 4437.2 → 4309.3 | 2781.1 → 2696.9 | 42.33 → 66.07 |
| -O0 | GC | Assembly | 884.4 → 799.9 | 679.2 → 610.0 | 119.43 → 642.84 |
| -O0 | no GC | Portable | 4503.7 → 4168.4 | 2802.1 → 2663.0 | 43.50 → 59.75 |
| -O0 | no GC | Assembly | 929.5 → 897.7 | 682.4 → 632.2 | 129.90 → 657.14 |
| -O2 | GC | Portable | 4290.4 → 4355.5 | 2633.9 → 2701.9 | 58.34 → 60.75 |
| -O2 | GC | Assembly | 750.9 → 790.1 | 541.1 → 558.2 | 524.03 → 854.57 |
| -O2 | no GC | Portable | 4224.3 → 4306.5 | 2674.1 → 2692.6 | 57.93 → 60.72 |
| -O2 | no GC | Assembly | 791.3 → 784.8 | 563.6 → 551.0 | 549.30 → 893.14 |

At -O2 with assembly the slowest new transfer trial exceeded the fastest
old trial in both modes. With GC the full handshake took 5.2% longer and
resumption took 3.2% longer. These measurements include both processes
and guest scheduling. They do not establish a general latency improvement.

One separate instrumented assembly run per configuration counted the
following client-plus-server totals for the nine measured batches (36 MiB).
Each endpoint dropped from 4626 requests of 16 KiB to zero. The runtime
still allocates smaller objects and the bridge still copies ciphertext.

| Optimization | Memory | Runtime bytes requested before → after | GC cycles before → after | Bridge copies and moves before → after |
| --- | --- | ---: | ---: | ---: |
| -O0 | GC | 181813149 → 27989553 | 154 → 2 | 34677 → 34686 |
| -O0 | no GC | 179789589 → 27369345 | 0 → 0 | 34677 → 34745 |
| -O2 | GC | 179640669 → 27670689 | 150 → 1 | 34682 → 34685 |
| -O2 | no GC | 180019101 → 28949649 | 0 → 0 | 34684 → 34693 |

All 36 focused integration test runs passed with the assembly provider.
Each optimization level ran nine sync cases and nine async cases covering
both memory modes, including cancellation, truncation, resumption, buffer
loans, owned cleanup and abandoned reads and shutdowns.

Use the distribution environment and GNU linker from the gate below.
The integration tests use the installed compiler and build two async
fixture helpers with the SDK's Zig. The shutdown helper's signed loop
counter introduced an undefined reference to __ubsan_handle_add_overflow
with Zig defaults. The fixture compiler now omits Zig's implicit UBSan
instrumentation when linking these C objects into a tn executable.
The probe runs in a separate guest and checks both endpoints after
warmup. Add --baseline only when measuring the previous SDK.

```
cargo test --offline --locked --release -p driver --target x86_64-unknown-linux-gnu --test tls --test tls_async --no-run --message-format=json > target/tls.jsonl
rustc --edition 2021 --target x86_64-unknown-linux-gnu -C linker=GNU_LINKER scripts/phase67/tls_probe.rs -o target/tls-probe
python scripts/phase67/check_tls_linux.py tests.log --vm VM --archive LINUX.tar --manager GNU_MANAGER --whpx --tests target/tls.jsonl
python scripts/phase67/check_tls_linux.py probe.log --vm VM --archive LINUX.tar --manager GNU_MANAGER --whpx --probe target/tls-probe
```

### Repeating the gate

Build distribution binaries with `TN_DISTRIBUTION=1`, locked release profiles
(opt-level 1, strip symbols). Link the MSVC driver and manager with
`-C target-feature=+crt-static`. Use the I5 GNU 2.28 Zig linker and C compiler
for Linux, including ring. Keep generated files under target. From the root

```
python scripts/phase67/windows_package.py LLVM_MINGW.zip I4.zip
python scripts/phase67/providers.py windows-gnu WIN_PROVIDERS
python scripts/phase67/standalone.py windows TN_EXE MANAGER_EXE I4.zip WIN.tar --providers WIN_PROVIDERS WIN_PIN
python scripts/phase67/standalone_windows.py WIN.tar MANAGER_EXE VM.iso
python scripts/phase67/providers.py linux-gnu LINUX_PROVIDERS
python scripts/phase67/standalone.py linux GNU_TN GNU_MANAGER zig-x86_64-linux-0.17.1.tar.xz LINUX.tar --providers LINUX_PROVIDERS LINUX_PIN
python scripts/phase67/standalone_linux.py VM LINUX.tar GNU_MANAGER
```

Use a fresh destination for each provider build. WIN_PIN and LINUX_PIN are
the printed index digests. On the packaging host use POSIX Perl with the
OpenSSL modules, GNU make (MAKE), LLVM ar, ranlib and strip, the pinned
LLVM-MinGW bin directory on PATH and Zig 0.17.1 (TN_ZIG). On Windows use
MSYS Perl and forward slashes for the compiler path. These tools are only
needed to produce the SDK.

Attach the test ISO read-only to a clean Server Core guest and run `GATE.CMD`.
Require four passes and `TN_I10_PASS`. Linux uses the existing QEMU base and
requires four passes and TN_VM_EXIT=0. Use --whpx on supported Windows
hosts. The guest extracts iproute2 and five runtime dependencies from
net-gate/ubuntu/packages to enable loopback. Windows uses the built-in
PowerShell to coordinate the two test processes.

### Recorded deferrals

The standalone gate targets native x86-64 executables. Shared libraries,
general package C linking and custom TLS prebuilds
still require a supported Clang setup. Musl, cross-ABI provider builds and
debugger packaging are outside this result. Direct LLVM/LLD integration remains a follow-up.
Review redistribution and source obligations separately before publishing
third-party binaries. These local archives are unsigned test artifacts.
