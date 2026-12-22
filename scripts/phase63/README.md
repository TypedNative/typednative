# Phase 63 release checks

Build the compiler from the revision under test with `cargo build --locked
--release -p driver --bin tn`. Use LLVM, an empty result directory per run,
both pinned providers from `third_party` and the project's normal toolchain
environment. Use E: for caches, outputs and temporary files on Windows.

## Consolidated I1–I10 release gate

Use Python 3.14+ with compression.zstd and cramjam, Node 24+, LLVM,
the native SDK, Perl and Make (NMake and NASM on Windows). Start in the
repository root with a new output directory. Run on both hosted targets.

~~~text
cargo build --release --locked -p driver --bin tn -p codegen-llvm --example phase63_runtime
python -B scripts/phase63/test_release.py
python -B scripts/phase63/release.py --tn TN --runtime EXPORTER --out OUT
~~~

TN and EXPORTER are target/release/tn and target/release/examples/phase63_runtime
(with .exe on Windows). The default builds the pinned sources in separate
caches for O0 portable, O2 Assembly and O2 portable. For trusted local builds
pass --bundles DIR (windows0, windows2 or linux0, linux2) and --baseline DIR
(portable windows2 or linux2). Each directory needs its adjacent .pin file.
Match the compiler source revision. Do not regenerate pins for unknown inputs.

On a Windows coordinator, add --guest-tn LINUX_ELF and supply both systems'
bundles, TN_VM_HOME and TN_VM_ZIG. This runs the installed public matrix
and then the instrumented guest using the same locked Ubuntu base. The VM
has no network. Native CI runs the host-side checks independently on each OS.

--only public, contracts, integration or instrumented selects one group.
Only a successful full run produces a passed.json with scope all. A failed
group exits nonzero. The public inventory includes all phase63_*.tn fixtures,
three layer regressions and the combined example. The contracts cover compiler
rejections, external codec and hybrid checks, HTTP and TLS. Integration covers
T8 and provider selection. For --release the standalone C checks match the
public provider at each optimization level. The instrumented IR bridge holds
the provider at O2 as in I10 while varying program and runtime optimization.
The two inline checks are experimental regressions. OpenZL, LZAV, alternative
NIST profiles and performance runs stay separate. See the [gate record](../../docs/status/phase-64.md).

## Installation and pinning

`install.py` installs the native compiler and checks the offline OpenSSL and c-ares source bundles
against their tracked indexes. It refuses unexpected files and verifies an
identical installation on a second invocation. Keep the expected manifest
hash separately. Use an installation prefix outside the checkout.

```powershell
py -3 -B scripts/phase63/install.py --tn target/release/tn.exe --out E:/tn63
py -3 -B scripts/phase63/install.py --tn target/release/tn.exe --out E:/tn63 --verify
$tn = "E:/tn63/bin/tn.exe"
```

For the [Phase 64 distribution checks](../../docs/status/phase-64.md), use a fresh
prefix. Format 2 includes both providers and rejects a format 1 prefix.

The optional `--build-twice` on the installer exercises a native source
build with Perl, make and Clang. It creates a new runtime cache. The release
matrix instead reuses previously built provider archives. Set
`TN_TLS_PREBUILT_DIR` and `TN_TLS_PREBUILT_SHA256` together. The compiler
verifies the header and archive tree, source identity, target, optimization
level and link mode. Treat pins as trusted release inputs. Never calculate a
new trusted pin from an unverified download.

Use `provider.py` only on a trusted local build of the bundled OpenSSL 3.5.9
using the options for its declared profile. Supply the build
directory containing the two static libraries and generated include tree.
Use a fresh parent directory and repeat for both program profiles. Record
the actual provider compiler and flags in the provenance argument. For the
Ubuntu guest we used `linux-x86_64`, Zig 0.15.2 targeting
`x86_64-linux-gnu.2.39`, `-g0 -O2` and `build_libs`. The fixed provider build
is shared by both program optimization levels. Recreate pins after edits
to provider sources or linker integration.

```text
python scripts/phase63/provider.py --build PATH --system linux --opt 0 --provenance BUILD_ID --out BUNDLES
```

## Matrix

```powershell
py -3 -B scripts/test_phase63.py check --tn $tn --out E:/checks63
py -3 -B scripts/test_phase63.py windows --tn $tn --out E:/win63 --bundles $bundles
py -3 -B crates/runtime-c/tests/phase63_archive.py
```

The check-only probes exercise view retention, key ownership, attempted
serialization and array-to-slice diagnostics. They are never executed.
The Windows runner builds seven programs with GC and no-GC at O0 and O2,
including the manual example, and verifies a byte-identical cache replay.
Omit `--bundles` for a native source build.

Run `python scripts/phase63/isolation.py --tn TN --out NEW_DIR --opt 0`
for each profile using the matching provider and pin. Change to `--opt 2`
and add `--no-gc` as appropriate. This native test inspects the Clang link
trace and objects for seven import sets, removes imports, checks cache
receipts, runs outputs and verifies failure with a missing provider.

For the installed Linux gate, cross-build the Rust driver with
`--target x86_64-unknown-linux-gnu` using the same linker environment as
Phase 51. Set `TN_VM_HOME` to the existing QEMU installation with the
Ubuntu base and Clang packages. Run one VM at a time.

```powershell
py -3 -B scripts/phase63/installed.py --tn target/x86_64-unknown-linux-gnu/release/tn --bundles $bundles
```

This creates the package in memory, verifies its files inside the guest,
and runs the installed Linux compiler and Clang in a clean working directory.
Require all four profile markers and `TN_VM_EXIT=0`. Check the printed
package hash against the release record. The separate `test_phase63.py linux`
command builds a fixture bundle for development. Its cross-build mode
accepts native crypto ELFs from `native_crypto.py`. Partial bundles cannot
certify the gate.

## Instrumented tests

Build `cargo build --locked --release -p codegen-llvm --example phase63_runtime`.
Run the following with the Windows compiler and matching local bundles.
For the Linux run also set `TN_VM_ZIG` and use a fresh output directory.
The optional `--build-only` defers execution to `scripts/qemu_linux.py`.

```powershell
$rt = "target/release/examples/phase63_runtime.exe"
py -3 -B scripts/phase63/native_tests.py --tn $tn --runtime $rt --bundles $bundles --out E:/native63
py -3 -B scripts/phase63/native_tests.py --tn $tn --runtime $rt --bundles $bundles --out E:/gnu63 --linux
```

These tests link the emitted IR with the production runtime and
test-only replacements for the codec and crypto fragments. They check exact
drop counts, GZip memory limits, provider failure paths, process identity,
authenticated messages and cleansing. Production binaries contain no
lifetime instrumentation.

## I5

Run from the repository root with a fresh output directory per platform.
The Linux cross build uses the same glibc compiler wrapper and QEMU base as
the other Linux matrices. The guest uses a private tmpfs for filesystem tests.

```text
python scripts/test_phase63_i5.py windows --tn PATH_TO_TN --out WINDOWS_OUT
python scripts/test_phase63_i5.py linux --tn PATH_TO_TN --out LINUX_OUT
python scripts/qemu_linux.py LINUX_OUT --opt both
python crates/runtime-c/tests/phase63_archive.py
python crates/runtime-c/tests/phase63_frames.py
```

The last test requires Python 3.14+ with compression.zstd, cramjam and clang.
It cross-decodes frames in both directions and probes working memory limits.

Release builds use checked-in C sources. Regenerate with Python 3.12+
and the original archives from
[Zstandard 1.5.7](https://codeload.github.com/facebook/zstd/tar.gz/refs/tags/v1.5.7)
and [LZ4 1.10.0](https://codeload.github.com/lz4/lz4/tar.gz/refs/tags/v1.10.0).
Run `python scripts/phase63/vendor_frames.py zstd.tar.gz lz4.tar.gz`.
The script verifies SHA-256 before running the pinned upstream amalgamator.
The two providers are compiled separately when the archive fragment is linked.

## I6

Use the same four pinned bundles and build the runtime exporter alongside
the driver. Each output directory must be new. The first command after the
build exercises normal Windows linking and compile-fail probes. The native
harness links LLVM output directly to the pinned provider and checks for
live keys, digest and MAC contexts at exit. On Windows, the Linux command
requires TN_VM_ZIG and TN_VM_HOME as for the release gate.

```text
cargo build --release --locked -p codegen-llvm --example phase63_runtime
python scripts/test_phase63.py windows --i6 --tn TN --bundles BUNDLES --out WIN
python scripts/phase63/native_tests.py --i6 --tn TN --runtime EXPORTER --bundles BUNDLES --out NATIVE
python scripts/phase63/native_tests.py --linux --i6 --tn TN --runtime EXPORTER --bundles BUNDLES --out LINUX
```

Use --build-only with --linux to defer execution, then run
`python scripts/qemu_linux.py LINUX --opt both` once the VM is free.

## I7

Use the I6 tools and pinned bundles. Run each command with a fresh output
directory. The native matrix includes I6, the provider vectors, drop checks
and I7. The Windows driver checks five programs and negative ownership probes.

```text
python scripts/test_phase63.py windows --i7 --tn TN --bundles BUNDLES --out WIN
python scripts/phase63/native_tests.py --i7 --tn TN --runtime EXPORTER --bundles BUNDLES --out NATIVE
python scripts/phase63/native_tests.py --linux --i7 --tn TN --runtime EXPORTER --bundles BUNDLES --out LINUX
python scripts/phase63/hybrid.py BUNDLES/windows2
```

The last command uses Node 24+ with native ML-KEM support and clang.
It compares the OpenSSL X25519MLKEM768 result with the separate component
operations over ephemeral test keys. All exchanges use process pipes.
BLAKE3 1.8.2 and libsodium 1.0.23 are built offline from the portable C
sources in third_party/blake3 and third_party/sodium. The files contain
upstream provenance, licenses and regeneration instructions. The sodium
object is compiled separately and linked only for std.crypto.

## I8

The I5 commands also exercise TAR, Brotli and all three column types in
every profile. Run `python crates/runtime-c/tests/phase63_tar.py` separately
to check USTAR with Python tarfile. The pinned Brotli sources and build
recipe are in third_party/brotli.

### Optional OpenZL experiment

This isolated TypedNative program selects the upstream OpenZL Zstd,
PivCo-Huffman and FSE graphs and verifies distinct frame sizes, exact
decoding and truncated input. FSE stays internal. The experiment processes
trusted generated blocks only. It has no working memory enforcement for
untrusted OpenZL data and makes no file compatibility guarantee across
OpenZL releases.

Use the same compiler, runtime exporter and Linux toolchain as I6.
Place the original [OpenZL archive](https://codeload.github.com/facebook/openzl/tar.gz/5617319efa8fb02271dd79156d352345ec607a8a)
in TARS as openzl.tar.gz along with the I5 zstd.tar.gz and lz4.tar.gz.
Python 3.12+ verifies the pins before extraction. The provider is built at
O1 once per platform. The TN program, runtime and adapter use all four
profiles. Builds use temporary files under the output directory.

```text
python scripts/phase63/openzl.py --tn TN --runtime EXPORTER --tars TARS --out EXP_WIN
python scripts/phase63/openzl.py --linux --tn TN --runtime EXPORTER --tars TARS --out EXP_LINUX
python scripts/qemu_linux.py EXP_LINUX --opt both
```

## TLS provider profiles

For native Windows x64 MSVC and Linux x86-64 source builds, select the
OpenSSL profile with `TN_TLS_PROFILE`. This affects both TLS and crypto.

| Value | Selection |
| --- | --- |
| `auto` (default) | Use assembly if the build CPU supports AES, PCLMULQDQ and AVX2 and the assembler is available. Otherwise use the portable build. |
| `portable` | Keep the pinned `no-asm` configuration. |
| `asm` | Require assembly. Missing assembler support is a build error. |

Auto uses the host for the default CPU or `native`. An explicit different
CPU or disabling AES, PCLMUL, AVX or AVX2 selects portable in auto.
Windows needs NASM on PATH. Linux checks the C compiler's assembler.
OpenSSL still dispatches instructions at runtime. No extra CPU flags are
added to application code. Set `portable` for a portable-only distribution.

A trusted prebuilt pin overrides automatic detection and requires no local
assembler. Forced profiles must match the pinned header. Invalid pins,
configuration errors and failed builds remain errors. Each effective
source profile has its own cache key. Regenerate prebuilt metadata with
the compiler sources used for the release. The NIST option remains an
experiment outside the automatic selection.

Run the pin and cache checks on the matching native host. BASE and ASM
must contain trusted O2 bundles and their pins. Omit `--nist` from the I9
benchmark for the two production profiles.

```text
python scripts/phase63/profiles.py --tn TN --portable BASE --asm ASM --out PROFILE_CHECK
python scripts/phase63/bench.py --baseline BASE --asm ASM --out PROFILE_BENCH --samples 9 --scale 8
```

### Linux-hosted automatic selection

Use the Linux x86-64 ELF of `tn` built from this checkout. The Ubuntu
guest needs the phase 51 toolchain packages in
`TN_VM_HOME/net-gate/ubuntu/packages`, including Clang, binutils, libc
headers, Perl and Make. The runner reuses the diskless Ubuntu base and
boots twice. Allow time for four full OpenSSL builds under CPU emulation.

```text
python scripts/phase63/linux_profiles.py --tn target/x86_64-unknown-linux-gnu/release/tn
```

Both guests run the installed Linux compiler with no profile override
or prebuilt pin. The first exposes AES, PCLMULQDQ and AVX2. The second
removes AES alone. Each compiles and runs `phase63_crypto.tn` at O0 and
O2 with GC enabled and disabled. The test locates the linked libcrypto
through the Clang trace and checks both the generated configuration header
and the archive members. The portable guest must have no AES-NI object.

## I9

Run on x86-64 with three local, trusted static builds of the vendored
OpenSSL 3.5.9. Start each Configure invocation in a separate empty directory.
Use the same target, compiler and O2 flags for all three builds. Read one
option per line from `third_party/tls/configure-options.txt`.

| Directory | Changes to the options |
| --- | --- |
| BASE | None |
| ASM | Omit `no-asm` |
| NIST | Omit `no-asm` and append `enable-ec_nistp_64_gcc_128` |

Windows uses `VC-WIN64A CC=clang-cl AR=llvm-lib /clang:-O2`, NASM for
assembly, and `jom build_libs`. Linux uses `linux-x86_64`,
`'CC=zig cc -target x86_64-linux-gnu.2.39 -g0' 'AR=zig ar' 'RANLIB=zig ranlib' -O2`
and `make build_libs`. Package each build with its own provenance and pin.
Keep experimental NIST bundles out of the compiler
cache and release distribution.

```text
python scripts/phase63/provider.py --system windows --opt 2 --build BUILD --out BASE --provenance BUILD_DESCRIPTION
python scripts/phase63/native_tests.py --i7 --provider-o2 --tn TN --runtime EXPORTER --bundles ASM --out TEST_WIN
python scripts/phase63/bench.py --baseline BASE --asm ASM --nist NIST --out WIN --samples 9 --scale 8
python scripts/phase63/bench.py --baseline BASE --asm ASM --nist NIST --out LINUX --linux --samples 3 --scale 1
```

Repeat packaging for ASM and NIST and for `--system linux`. Repeat the
native tests for NIST and with `--linux` for each candidate. Use a fresh
output path per run. The fixed O2 option applies only to the provider.
All four program modes still run. Linux uses the same TN_VM_ZIG and
TN_VM_HOME setup as the native tests. Use `--linux --cpu qemu64` for a
compatibility check. Guest timings include CPU emulation.

The benchmark checks the bundle pins and profile macros, rotates profile
order and reports median time per operation or decimal MB/s. Speedups are
baseline time divided by candidate time. Raw measurements are in
`samples.csv`. Sizes and bundle hashes go to stderr. A unit of scale
processes 64 blocks of 16 KiB per bulk operation, 20 Ed25519 operations
per direction and five new TLS connections per group. TLS uses in-memory
BIOs and verifies a fresh certificate chain. The crypto executable calls
the native std.crypto entry points. These are provider measurements,
independent of TypedNative GC and network latency.

## I10

Run the I5 command above for the full archive matrix, direct queries and
the positive `@constant_time` fixture. Run the negative compiler tests with
`cargo test --locked --release -p driver --test phase63_ct`.
Use the I7 runtime exporter, trusted O2 provider bundles and the usual
TN_VM_ZIG / TN_VM_HOME settings. The inline secret experiment lives in
`inline.tn` and `inline.c`, outside the default runtime. One stable native
owner contains the 32-byte X25519 shared secret. Only its token moves.
The test registry holds 64 simultaneous owners. It wipes the owner before
freeing it, including registration failure. The fixture checks moves and
early returns. The standalone C test observes the wiped storage.

```text
python scripts/phase63/native_tests.py --i10 --provider-o2 --tn TN --runtime EXPORTER --bundles ASM --out NATIVE_WIN
python scripts/phase63/native_tests.py --i10 --provider-o2 --tn TN --runtime EXPORTER --bundles ASM --out NATIVE_LINUX --linux
python scripts/phase63/lzav.py --tn TN --runtime EXPORTER --header CACHE/lzav.h --out LZAV_WIN --fetch
python scripts/phase63/lzav.py --tn TN --runtime EXPORTER --header CACHE/lzav.h --out LZAV_LINUX --linux
python scripts/qemu_linux.py LZAV_LINUX --opt both
```

Use `--fetch` only for an absent header. For offline runs supply the
[upstream MIT header](https://github.com/avaneev/lzav/tree/5a60cfd78e6f6dd8347a905d520b8d03ff5ea2f4)
with its notice. The adapter checks the pinned digest before compilation.
The experimental raw format 4 accepts trusted blocks up to 1 MiB with a
known original length. Authenticate the input separately. The benchmark
compares raw LZAV and LZ4 blocks using preallocated buffers.

Build `bench_queries.c` with Clang C11, `-O2 -ffp-contract=off` and the
platform math library. Pass 50 for timing or 0 for correctness checks.
Build `inline_bench.c` with Clang C11 at O2, the same include directory,
libcrypto and system link flags as `native_tests.py`. Pass 2048 for a
paired batch. See the [measurements](../../docs/status/phase-63-i10.md).
