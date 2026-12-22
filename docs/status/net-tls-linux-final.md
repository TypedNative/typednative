# Linux TLS final acceptance

2026-11-30; observed HEAD `92c01484290d481662b0e201d5c0e09a04a2c58a` with uncommitted work.

**Reviewed final Linux acceptance passed: public21/21, GC/no-GC, matching unchanged
current sources.** Independently validated native constructors132, engine9 modes
and metrics2 tests are reused by exact native-input manifest equality. Following
the read-parameter unwrap and aggregate-component corrections, the coordinator gave
a new FINAL READY signal. The separate reviewed freeze/build/replay uses
`linux-final-reviewed-*`; the pre-followup snapshot below is retained intact.
The Linux validation worker changed only this record and retained evidence;
production and phase-status integration belongs to the coordinating delivery.

## Reviewed final snapshot

The new freeze captured **6563 files**, zero changes during copying, and **zero
native-input differences** from the independently validated native baseline.
The native constructor/engine/metrics results below therefore remain applicable.
Manifest SHA256:
`2fc2d5f05d0860fe9f1390865b4836893e330912fea44c9a16fa8463de77ff46`.
Exact hashes: `target/tls-implementation/linux-final-reviewed-source-manifest.json`;
snapshot: `linux-final-reviewed-source`; freeze record: `linux-final-reviewed-freeze.json`.

Commands for this distinct replay:

```powershell
python target/tls-implementation/linux-final-reviewed-prepare.py
python target/tls-implementation/linux-final-reviewed-freeze.py
pwsh -File target/tls-implementation/linux-final-reviewed-build.ps1
python target/tls-implementation/linux-final-reviewed-stage.py
wsl -d tn-linux -- sh target/tls-implementation/linux-final-reviewed-public.sh
python target/tls-implementation/linux-final-reviewed-verify.py
```

Preparation, freeze, reviewed cross-build, stage generation, public replay and
post-run source verification all exited **0**. Build records have
`build-finished.success=true` and both executable artifacts `fresh=false`;
`CARGO_INCREMENTAL=0`. New WSL root:
`/root/tn-tls/linux-final-reviewed-public-2fc2d5f05d08`.

The public suite passed **21/21**, **0 failed**, **0 ignored**, **0 filtered out**,
in **436.40 seconds** (shell elapsed437). It includes ten paired GC/no-GC runtime
cases and the source-matrix test checking 17 programs in both modes. The native
clock/negative controls detailed below remain applicable without rerunning or
changing their tests.

The final post-run check found **6563 current inputs** and **6563 frozen inputs**,
with **zero changed/added/deleted inputs** and zero frozen-source changes. Native
input equality was established at freeze; current-source equality after the run
therefore also preserves that native acceptance basis.

Exact reviewed results: `target/tls-implementation/linux-final-reviewed-public-evidence/`
contains `driver-tls.log`, `driver-tls.exit` (0), `driver-tls.seconds` (437),
`public-list.log` and `binaries.sha256`. The WSL hashes match the cross-built hashes.
`linux-final-reviewed-postrun-source-check.json` records final source equality;
`linux-final-reviewed-artifacts.json` records artifact paths and hashes.

| Reviewed Linux artifact | SHA256 |
| --- | --- |
| Compiler `tn` | `6fa41e28713ae1ea95444bd953a2742ac4a244b301a79a15b7166f4ccb94fb19` |
| Public suite `tls` | `71cd92b3fe6b0a5b8d60e365d9b58136407a350cd59c44d73f3052459c0d5c82` |

The coordinator's supplied Windows reviewed compiler hash is
`2300114f97a90b071d8229d28f1d852a71ae43aec63c10c3ecd1a4bfd54efcd3`;
it is an external coordination reference, not the Linux artifact hash.

## Independent native acceptance

Fresh execution on WSL distro `tn-linux` passed:

| Suite | Result | Wall seconds |
| --- | --- | --- |
| Constructor | 1 Rust test; 132 checks, zero failures | 11 |
| Engine | 1 Rust test; nine modes, all pass | 12 |
| Metrics | 2 Rust tests, zero failures | 41 |

Native binaries were reused from the prior Linux snapshot only after comparing all
tracked and untracked nonignored inputs in `crates/runtime-c/`, `crates/link/`,
`crates/test-support/`, and `third_party/tls/`: **zero differences** against
`linux-acceptance/source-latest-before.json`. Full current preparation inventory:
6556 files. This establishes native input equality, not final compiler equality.
Comparison evidence: `target/tls-implementation/linux-final-preparation.json` and
`linux-final-preparation-manifest.json`.

Exact commands, from repository root:

```powershell
python target/tls-implementation/linux-final-prepare.py
wsl -d tn-linux -- sh target/tls-implementation/linux-final-native.sh
```

Both successful commands exited 0. The first native staging attempt exited 1 before
tests because it assumed installed archives at `$TN_TLS_PROVIDER_DIR/lib/*.a`.
That variable points to the offline source bundle; the corrected script hashes the
actual cached archives instead. No test assertion or threshold was changed.
The initial sandbox WSL inventory failed with `E_ACCESSDENIED`; authorized elevated
WSL execution worked.

The shell script sources `/root/tn-tls/provider_env.sh`, stages binaries into
`/root/tn-tls/linux-final-native/bin`, and runs each with
`--test-threads=2 --nocapture`, using isolated Scratch and metrics directories.
The provider is OpenSSL 3.5.9; C harnesses retain `-std=c11 -Wall -Wextra -Werror -O2`.
Copied logs, per-suite exit codes and elapsed seconds are retained under
`target/tls-implementation/linux-final-native-evidence/`; `overall.exit` is 0.

Application-clock controls remain intact. Concurrent handshakes verified
`2051222400` with selected intermediate 12 and `1735689600` with intermediate 11;
nested handshakes verified the same distinct times and choices with `nested=1`.
The wrong-time negative control failed its intended `p.cr==-9` assertion before the
production suite passed. Provider allocation and RNG negative controls also failed
their intended assertions; production allocation mode mapped 16 actual allocation
faults to 16 resource errors. These are generated-control mutations only.

The nine engine modes are `normal`, `tamper`, `concurrent`, `nested`, `budget`,
`alpn-alert`, `provider-errors`, `provider-rng`, and `provider-alloc`.

Metrics reported a maximum combined requested-allocation peak of **1751081 bytes**,
a maximum observed native step of **217.821895 ms**, six checkpoint cancellation
stops, and maximum observed token-to-return **0.117272 ms**. Normal, 102797-byte
certificate and RSA4096/16-peer cases each returned to a stable provider baseline
and zero native live bytes; failure paths also ended with zero native live bytes.
The deliberate leak control failed `baseline[0]==0 && blocks[0]==0` as required.
These measurements exclude allocator overhead, stack/static/OS memory and RSS;
they do not establish a hard realtime or arbitrary asynchronous cancellation bound.
Raw data: `linux-final-native-evidence/metrics-native/metrics.log`.

SHA256:

| Artifact | SHA256 |
| --- | --- |
| Native engine Rust binary | `31a8432eee2ef5ca6e58d0827f03b3a3262e106922507304f209b9e9cce88190` |
| Native constructor Rust binary | `24387e6ca6f5d7e1ffe94fa76ff075ed38cb32d9f0a4e2d59aff017f257f6617` |
| Native metrics Rust binary | `4d6926bac9805f0aa31095838361429f7ab31b6e1dcdfa2c36c4f8f0ff63d112` |
| Provider libcrypto.a | `2d9033be47c3eeccc0eb7e5aa7873f0bc34bda513fff1638178b166c1214f274` |
| Provider libssl.a | `a35ec84ba3ff2a15ff8e544da21f9a834f02a9c87a64c8509e8962c9844bb619` |

## Pre-followup compiler/public acceptance

Executed for the authorized pre-followup snapshot:

```powershell
python target/tls-implementation/linux-final-freeze.py
pwsh -File target/tls-implementation/linux-final-build.ps1
python target/tls-implementation/linux-final-stage.py
wsl -d tn-linux -- sh target/tls-implementation/linux-final-public.sh
python target/tls-implementation/linux-final-verify.py
```

The freeze captured **6559 files**, with zero changes during copying and zero
native-input changes since the independent native replay. Manifest SHA256:
`1ed413cd4fc2072d914982cbba33205a54b47dd5270e98e5dc7f203982c9b57e`.
Exact per-file hashes are in `target/tls-implementation/linux-final-source-manifest.json`;
the snapshot is `linux-final-source`. The build uses that frozen directory and
isolated `linux-final-build-target`:

```text
cargo zigbuild -p driver --test tls --bin tn --target x86_64-unknown-linux-gnu --message-format=json
```

Build exited **0**, `build-finished.success=true`, both executable artifacts
`fresh=false`. `CARGO_INCREMENTAL=0` was set for the successful retry.
The first sandbox attempt failed with Zig `CacheCheckFailed`; the authorized
retry reached driver compilation but failed with `no space on device`.
Only this run's inactive `linux-final-build-target/x86_64-unknown-linux-gnu/debug/incremental`
was removed (457324937 bytes); free space immediately afterward was 706375680 bytes.
The disk-full failure log/exit are retained as `linux-final-crossbuild-disk-full.*`.
No shared cache, source snapshot, required binary or library was deleted.

| Final Linux artifact | SHA256 |
| --- | --- |
| Compiler `tn` | `04d1dc4be667e5ae8cb0de1b3c927b854481409275d163f96c109543dd280128` |
| Public suite `tls` | `adfc4bcd49d4057b7e5b12215a55c8f1ecf48a6cb0dd7e819cb2f8f639798865` |

Staging records compiler/test binary hashes, installs into a manifest-specific WSL
ext4 directory `/root/tn-tls/linux-final-public-1ed413cd4fc2`, and sets `TN_TEST_TN`
to that compiler. The unmodified public Rust suite passed **21/21 tests**, zero
failures/ignored/filtered, exit **0**, in **647.91 seconds** (shell elapsed648).
This includes GC/no-GC checked configurations, generic memory/cancellation, owning
transport-error cleanup, happy client/server loopback, truncation poison, expired
and not-yet-valid application times, wrong trust, unknown SNI and ALPN mismatch;
the source matrix checks 17 programs in both GC modes.

Evidence is in `target/tls-implementation/linux-final-public-evidence/`, including
`driver-tls.log`, `.exit`, `.seconds`, `public-list.log` and `binaries.sha256`.
WSL binary hashes equal the Windows-built artifact hashes above.

The post-run source checker exited **0**: all **6559 current inputs** and **6559
frozen inputs** remain identical to the exact manifest, with no additions,
deletions or changed contents at that check. Evidence:
`target/tls-implementation/linux-final-postrun-source-check.json`.
The coordinator's forthcoming read-provenance correction is not covered by this
snapshot result, even though its source tree had not changed at the post-run check.
That pre-followup designation was subsequently superseded by the separately
authorized reviewed snapshot above.

```yaml
spec_ref: "net-tls-specification.md rev1 frozen; validation only"
files_changed:
  - path: docs/status/net-tls-linux-final.md
    why: "Scoped native evidence and reviewed matching-current-source Linux acceptance; preserve pre-followup replay."
  - path: target/tls-implementation/linux-final-*
    why: "Isolated preparation scripts, manifests and fresh native evidence."
invariants_preserved:
  - "Application timestamp, distinct concurrent and nested verification contexts."
  - "Original test assertions, controls and thresholds."
  - "Production files and synchronized phase status remain untouched."
spec_gaps_found: []
tests_added: []
commands_run:
  - cmd: "python target/tls-implementation/linux-final-prepare.py"
    result: pass
    note: "6556 inputs; native source difference empty."
  - cmd: "wsl -d tn-linux -- sh target/tls-implementation/linux-final-native.sh"
    result: pass
    note: "Constructors132, engine9 modes, metrics2 tests; overall exit0."
  - cmd: "pwsh -File target/tls-implementation/linux-final-build.ps1"
    result: pass
    note: "Fresh Linux compiler and public suite; exit0 after owned cache reclamation."
  - cmd: "wsl -d tn-linux -- sh target/tls-implementation/linux-final-public.sh"
    result: pass
    note: "Pre-followup snapshot21/21, zero failures, exit0, 647.91s."
  - cmd: "python target/tls-implementation/linux-final-verify.py"
    result: pass
    note: "Post-run zero changes across6559 current and frozen inputs; exit0."
  - cmd: "python target/tls-implementation/linux-final-reviewed-prepare.py"
    result: pass
    note: "Distinct reviewed script/build/evidence names; prior results preserved."
  - cmd: "python target/tls-implementation/linux-final-reviewed-freeze.py"
    result: pass
    note: "6563 inputs; zero copy drift and native-input differences; exit0."
  - cmd: "pwsh -File target/tls-implementation/linux-final-reviewed-build.ps1"
    result: pass
    note: "Fresh reviewed Linux compiler/public suite, isolated target, incremental disabled; exit0."
  - cmd: "python target/tls-implementation/linux-final-reviewed-stage.py"
    result: pass
    note: "Unique manifest-specific WSL staging, exact new artifact hashes; exit0."
  - cmd: "wsl -d tn-linux -- sh target/tls-implementation/linux-final-reviewed-public.sh"
    result: pass
    note: "Reviewed public21/21, zero failures, GC/no-GC; exit0, 436.40s."
  - cmd: "python target/tls-implementation/linux-final-reviewed-verify.py"
    result: pass
    note: "Final zero changes across6563 current and frozen inputs; exit0."
metrics_exceeded: []
open_risks: []
```
