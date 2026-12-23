# Phase 67 — I1 native toolchain evaluation

## Decision

Keep MSVC as the Windows default. Advance LLVM-MinGW UCRT as the first
Windows GNU candidate for I2, with Zig cc as the cross-target candidate.
The smaller full Zig distribution and its Linux support are useful when a
single download needs multiple targets. Neither candidate is integrated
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
