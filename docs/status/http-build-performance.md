# HTTP and HTTPS build performance

## What changes in a normal build

The driver still runs semantic analysis. For a non-shared LLVM build with no coverage or IR dump, it checks the program key, linked executable digest and LLVM cache tag before constructing the LLVM module. A missing or changed executable takes the regular build path. The compiler identity, source and dependency fingerprints, native inputs, link options, GC mode and optimization settings still participate in the cache key.

For large executables without additional link inputs the LLVM backend follows symbol references from retained code and globals. Only internal helpers, selected private tables, standard library bodies and their generated callbacks can be removed. The pass runs before debug symbol renaming. It leaves modules with quoted references or assembly alone. Dumps, shared libraries and coverage retain full emission.

## Offline OpenSSL distribution

The default source build continues to use the local native cache. One validated plan supplies the program key, native provider build and TLS fragment fingerprint. No program-global cache of source digests is used.

To distribute a native executable provider, run the exporter with the normal OpenSSL build tools installed. The destination directory must be new. Use a separate export for each host and optimization level. This example targets the host default and `-O0`.

```powershell
cargo +stable build --offline --release -p link --example tls_provider
target/release/examples/tls_provider.exe target/native-cache target/openssl-host-O0 0
```

The exporter prints `TN_TLS_PREBUILT_SHA256`. Keep that value with the trusted release metadata and distribute the whole directory, including its license. The digest covers relative names and bytes of the unpacked tree, including headers, both archives, the target description and the producing toolchain fingerprint. A ZIP file has a different digest.

On a consumer with the matching compiler, pinned source bundle and Clang, set both environment variables for the build.

```powershell
$env:TN_TLS_PREBUILT_DIR = (Resolve-Path target/openssl-host-O0).Path
$env:TN_TLS_PREBUILT_SHA256 = "<digest from the trusted exporter>"
target/release/tn.exe build example.tn -o target/example.exe
```

No Perl or Make is needed on this path. Missing pins, modified files and incompatible source or target settings fail the build. Unset both variables to use normal source builds again. The command-line exporter covers the default host executable. The Rust export API accepts an explicit target, optimization level and shared setting.

## Experiments

Use release compilers and the same input and flags. Start each pair with an empty `TN_INCR_DIR`, a distinct output and a populated native runtime cache. Repeat the command without edits. Compare medians separately for the first and second builds. The HTTP input is `crates/driver/tests/http_upload_cases.tn`. The HTTPS input is the generated loopback client and listener fixture from `crates/driver/tests/tls.rs` with its embedded certificates.

A change to one return constant left 583 of 835 HTTP definitions and 1,157 of 2,068 HTTPS definitions byte-identical. In both experiments all four LLVM bitcode partitions changed. A prototype extracting and compiling four changed functions at a time with `llvm-extract` and Clang took 0.47–0.70 seconds per sampled batch, excluding module assembly and linking. The retained implementation caches the whole program.

Direct four-way `llvm-split` externalized local symbols and conflicted with the runtime's `tn_bounds_check`. With `--preserve-locals`, splitting plus compilation took 1.78 s versus 1.55 s serial for HTTP and 9.68 s versus 8.80 s serial for HTTPS in the sampled run. The compiler keeps serial native lowering and requires no new LLVM tools.

## Windows x64 sample on 2026-12-12

Three pairs per release compiler, default TypedNative build flags. Timings are wall-clock seconds on a shared workstation. Other tests were running during some samples. Each list is in run order.

| Program | Build | Previous | Current | Median change |
| --- | --- | --- | --- | --- |
| HTTP | Empty program cache | 9.44, 8.65, 9.08 | 5.61, 5.67, 6.21 | 9.08 to 5.67 (37.6% less) |
| HTTP | Unchanged | 3.79, 3.88, 3.71 | 3.07, 3.09, 3.20 | 3.79 to 3.09 (18.5% less) |
| TLS | Empty program cache | 25.72, 29.10, 25.37 | 18.12, 18.37, 21.14 | 25.72 to 18.37 (28.6% less) |
| TLS | Unchanged | 12.17, 15.94, 14.50 | 11.49, 8.50, 8.81 | 14.50 to 8.81 (39.2% less) |

Building the native provider from source and exporting the package took 302 seconds. A separate HTTPS build using an empty runtime cache and the prebuilt package completed in 21.78 seconds with Perl and Make unavailable. These two measurements cover different work. The standalone verifier accepted both reduced modules. The HTTPS integration test passed with the unpacked package in both GC modes. Repeated loopback cases 27 and 28 exposed intermittent server exit code 3 in both versions (7 of 112 before and 10 of 112 after). All clients in that probe returned success. No runtime change was made to address this instability.

## Incremental frontend and `tn daemon`

Start `tn daemon` in the project directory and keep that process alive. The worker accepts one command per line from standard input. It handles requests sequentially and never opens a network listener. The automatic command-line worker described below can also keep the frontend alive across invocations.

```text
build src/main.tn -o target/app.exe
build src/main.tn -o target/app.exe
stats
check "source tree/src/main.tn"
clear
quit
```

For automation, start `tn daemon --stdio`, wait for `ready` and send one line at a time. Read stdout until `done N` for the request's exit code, draining stderr concurrently for diagnostics. Double quotes group paths and backslashes are literal. EOF also stops the worker. The working directory and environment are inherited at startup. Restart after replacing the compiler or changing its environment.

`stats` reports cache counters for the current entry point. `clear` releases the in-memory state, leaving on-disk artifacts intact. Switching the entry point also resets this state. Each build and check gets its own diagnostics, and the output is still checked against the linked artifact digest.

### Invalidation

The loader interns embedded modules so spans retain their source IDs. Discovery checks current package metadata, module bindings and reachable sources at every request. Unrelated files in the same package can change without invalidating the checked program. For a compatible body edit, the type checker reuses unchanged modules after comparing declarations and definition order. A signature or graph change requires a fresh check. Whole-program semantic reuse requires matching dependencies and options. Body edits still rerun lowering, MIR analyses and native code generation.

### Measurement

Run the following from the repository root with the normal native toolchain environment. The benchmark uses a separate program cache, a first build and seven timed requests. It reports the median excluding the first build and leaves diagnostics and the output in the reported target directory.

```powershell
./scripts/bench_frontend.ps1 -Source crates/driver/tests/http_upload_cases.tn -Iterations 7
./scripts/bench_frontend.ps1 -Source target/body2_https_gc.tn -Iterations 7
```

The second command uses the locally generated HTTPS fixture from the previous benchmark. Substitute the corresponding locally generated file if its path differs.

Windows x64 sample, release compiler, default build flags, 2026-12-12. The first three measurements used a temporary in-process harness with three warm samples per stage. The final measurements use the public protocol and seven warm samples with no other test suite running. Each row is cumulative. Differences between the last two rows also reflect the harness and system load.

| Stage | HTTP | HTTPS |
| --- | ---: | ---: |
| Previous standalone reference | 3,090 ms | 8,810 ms |
| Stable stdlib parsing and resolved type cache | 3,009 ms | 8,548 ms |
| Reuse completed semantic analysis | 198 ms | 799 ms |
| Check reachable dependencies before copying checked data | 123 ms | 776 ms |
| Public daemon, unchanged inputs | 85.40 ms | 678.55 ms |

The first daemon builds took 5.44 s and 18.48 s. A separate edit probe changed one return constant in each fixture. The parse misses rose from 32 to 33 and from 34 to 35, respectively. Both reported one incremental type check. The edited builds took 5.91 s and 23.35 s under concurrent test load, followed by warm requests of 176 ms and 732 ms. The large speedups in the table apply to unchanged requests.

## Incremental compilation after a source edit

Interactive `tn build` and `tn run` start or reuse a local worker. VS Code build and run tasks enable it by default through `typednative.tn.daemon`. Set `TN_DAEMON=0` to disable it or `TN_DAEMON=1` to enable it with redirected stderr. JSON diagnostics and shared builds use the standalone path. The explicit `tn daemon --stdio` interface remains available.

Workers are scoped to the compiler path and modification time, current directory, environment and arguments after the command name. A private mailbox under `~/.tn-workers` holds file locks, output and completion records. Requests can select build or run for the inherited arguments only. The client starts the compiled program with its own stdin and the package environment. Workers exit after 90 idle seconds or 64 requests. Set `TN_DAEMON_MAX_REQUESTS` to a smaller positive limit to bound memory for long editing sessions. A new environment, a new target or different flags can start a separate worker.

### Scope and invalidation

* Within the last successful declaration snapshot, edits can change expressions, calls, control flow and locals. The resolver allocates entry-module locals after dependency bodies. If definition order changes, only a suffix of locals in edited sources qualifies for type-table reuse. Failed compatibility checks trigger fresh lowering.
* Raw HIR and MIR reuse requires compatible identities, signatures and spans, matching source text for edited files, and acceptance by the incremental type checker. Closure owners and the synthetic prelude are lowered again. Retaining pre-rewrite MIR costs additional worker memory.
* The worker groups specializations and lifted closures by declaration. Fingerprints combine source text (including trivia), structural types, local access, MIR operations and call targets. Changes propagate through the union of old and new reverse call graphs. Indirect and unresolved calls conservatively invalidate their callers. The graph selects which local ownership and access checks to repeat even after fresh lowering. Global effect, escape and liveness facts are recomputed. Set `TN_INCR_LOG=1` for per-request body and check reuse counts.
* Unoptimized LLVM executables with at least 1 MiB of IR, no explicit link inputs and up to 16 application units can use native partitioning. The support object retains shared helpers, async support and functions tied to private symbols. The linker follows LLVM symbol references from support to group reachable stdlib definitions together. Remaining eligible stdlib definitions form a second object. Both groups are optional. A worklist handles cycles and address-taken functions. Only referenced cross-unit function declarations are added to support and the library groups. Ordinary application definitions are grouped by source. Unsupported IR, failed unit compilation or failed linking falls back to the whole module. `TN_NATIVE_UNITS=0` disables partitioning. `TN_NATIVE_CACHE=0` disables object reuse. Use a new `TN_INCR_DIR` to avoid previous executable hits during comparisons.
* Keys include LLVM text with transitively referenced metadata, unit-local metadata numbering, unit ordinal, target flags and Clang version. Layout, generated name and metadata changes can invalidate otherwise unchanged modules. A two-source HTTP probe changing a library function from 1 to 9 reused support and main in a single daemon. Two independent cold compiler processes missed all three objects.

### Measurements

Windows release compiler, default debug target, cached runtime and TLS provider. The HTTP upload and generated HTTPS fixtures changed the first error return from 1 to 9. Times are wall seconds for the first build after writing the file. The feature stages are cumulative, with one observation per stage. The original references were measured under concurrent load. Scheduling differences preclude attributing small timing differences to a particular change.

| Stage | HTTP | HTTPS |
| --- | ---: | ---: |
| Previous edit probe | 5.909 | 23.353 |
| Function HIR and MIR | 6.688 | 18.251 |
| Selective ownership and access | 5.481 | 17.165 |
| Reusable native support | 5.269 | 11.447 |
| Per-module native cache | 3.851 | 11.431 |
| Automatic CLI, first edit | 4.142 | 11.174 |
| Automatic CLI, median of three edits | 4.142 | 12.775 |

Automatic CLI cold builds took 8.513 and 22.122 seconds. Successive return values 9, 8 and 7 took 4.142, 4.640, 4.065 seconds for HTTP and 11.174, 13.757, 12.775 seconds for HTTPS. The worker reused support on all six edits and rebuilt the only application unit each time. The extra module cache therefore has no incremental hit to explain the HTTP difference in this single-source workload. The CLI measurement includes process startup and IPC. The automatic worker brings reuse to independent commands. It does not consistently beat an already connected stdio daemon.

To repeat with a standalone fixture containing `return 1;`, the script copies the source under target and edits that copy. Omit `-Automatic` for the foreground daemon. Omit both switches for the unchanged-build benchmark.

```powershell
./scripts/bench_frontend.ps1 -Source crates/driver/tests/http_upload_cases.tn -Iterations 3 -EditReturns -Automatic
```

### Body edits and dependency invalidation

Each column after the cold build is the first build following a source edit on disk. The edits replace the original error return with an expression, a branch calling `ctx.environment.args()`, then a local binding and addition. The harness ran the executable outside the timing window and verified exit codes 1, 9, 8 and 7. Each compiler and fixture used a separate cache directory. The automatic worker stayed alive across each sequence.

| Fixture and compiler | Cold (s) | Expression | Branch | Local | Median excluding cold |
| --- | ---: | ---: | ---: | ---: | ---: |
| HTTP previous | 9.840 | 5.899 | 6.090 | 5.991 | 5.991 |
| HTTP graph | 9.868 | 4.241 | 4.299 | 4.316 | 4.299 |
| HTTPS previous | 21.860 | 19.165 | 19.529 | 28.224 | 19.529 |
| HTTPS graph | 22.085 | 11.844 | 18.444 | 12.450 | 12.450 |

Median time dropped 28.2% and 36.2% against the same edits. Each edit has one observation. Concurrent work may have inflated the last previous HTTPS sample. Compared with the earlier literal-only medians, HTTP took 0.16 s longer and HTTPS took 0.33 s less.

The worker reused 2,582–2,644 raw bodies and 1,463–1,559 local checks per HTTP edit, and 3,489–3,578 bodies and 1,800–1,951 checks per HTTPS edit. The native support object hit on five edits. The HTTPS branch made 11 more LLVM definitions reachable (2,068 to 2,079), including argument collection and array helpers. Removing the branch recovered the original support object.

To repeat the timing sequence on a copy of the fixture, run the following command. The script measures compilation only.

```powershell
./scripts/bench_frontend.ps1 -Source crates/driver/tests/http_upload_cases.tn -EditBodies -Automatic
```

### Native library partitioning

Same Windows fixtures, release compiler, default debug target, independent cache directories, automatic daemon, cached runtime and TLS provider. The previous row for each fixture is from the body-edit experiment above. All eight processes returned their expected codes. Each edit was timed once.

| Fixture | Cold (s) | Expression | Branch | Local | Median excluding cold |
| --- | ---: | ---: | ---: | ---: | ---: |
| HTTP previous | 9.868 | 4.241 | 4.299 | 4.316 | 4.299 |
| HTTP partitioned | 10.225 | 3.950 | 3.979 | 4.017 | 3.979 |
| HTTPS previous | 22.085 | 11.844 | 18.444 | 12.450 | 12.450 |
| HTTPS partitioned | 22.184 | 11.934 | 12.393 | 10.824 | 11.934 |

For the HTTPS branch, the compiler reused both support (6,611,929 bytes) and its library dependencies (2,542,392 bytes). It rebuilt the application and a 2,550,774-byte library object in place of the earlier 11,638,940-byte support rebuild. The remaining five edits reused all three non-application objects. Timing differences include scheduling variance. Cold builds were slightly slower in this run.

The graph partitions at the boundary of support reachability. Changes within one group still rebuild that entire group. Shared types, globals and generated names can invalidate multiple groups. The frontend, whole-program LLVM emission, cache checks and final link still run on edits.

### HTTPS teardown investigation

The Windows loopback test ran cases 24–28 in both synchronous and asynchronous mode. Each iteration starts a fresh server and client. Instrumenting the original fixture showed the same failure in all four configurations. The client had validated the HTTP result and exited successfully, and the server reported a TCP reset during `finish_response`. This race also appeared with native partitioning disabled.

| Native units | GC | Failures before (8 rounds) | Failures after (10 rounds) |
| --- | --- | ---: | ---: |
| On | On | 4/80 | 0/100 |
| On | Off | 4/80 | 0/100 |
| Off | On | 5/80 | 0/100 |
| Off | Off | 3/80 | 0/100 |

The test client now waits for TLS peer closure on the final redirect response, the explicit pooled HEAD lease and the upload response. The intermediate 307 and managed HEAD release their connections inside the client API. For those bodyless responses only, the server fixture allows a transport reset at final shutdown after a successful header write. Both processes must still pass, including validation of the redirect destination or rejection and the final HTTP status. These numbers measure test failures, not the absence of TCP resets. Production shutdown semantics are unchanged.

To repeat the complete integration case with the TLS test toolchain configured, run the following from the repository root. The Rust test builds with and without GC and runs both transport modes. Use separate build directories or clear any externally configured executable cache between configurations.

```powershell
$env:TN_DAEMON = '0'
foreach ($round in 1, 2) {
    foreach ($units in '1', '0') {
        $env:TN_NATIVE_UNITS = $units
        cargo +stable test -p driver --test tls https_url_client_and_tls_listener_share_deadline_and_identity -- --exact
        if ($LASTEXITCODE) { throw "HTTPS failed in round $round with TN_NATIVE_UNITS=$units" }
    }
}
```

### Incremental LLVM emission

The daemon retains ordinary and async body IR before the attribute and debug passes. Reuse requires frontend replay, equal final MIR, compatible target, GC, layouts, symbol bindings, call access, destructor glue, interface tables, loop gates and compatible string and loop numbering. The worker restores per-body globals, intrinsic declarations and loop metadata, relocates attribute facts and recreates debug anchors. Module-wide attributes, debug attachment, reachability and symbol rewriting still run. With native units the linker writes the whole .ll file only for fallback.

The limit is 128 MiB of retained body text per worker. MIR snapshots and side tables cost additional memory. Optimized, shared, coverage and experimental owner-slot, dynamic loop or proven-bounds builds use full emission. Set `TN_LLVM_CACHE=0` to disable body caching. `TN_INCR_LOG=1` reports body count, raw bytes and emission time. `TN_VERIFY_LLVM_CACHE=1` compares the resulting IR byte for byte with a second full emission on cache hits. Keep verification off for timing.

Same three edits and original standalone inputs as the native partition run, including the original generated HTTPS fixture from before the TLS test adjustment. Windows release compiler, default debug target with GC, automatic worker and separate cache directories. Each row is one sequence of edits. The control uses the new binary with just LLVM body reuse disabled.

| Fixture | Cold (s) | Expression | Branch | Local | Median excluding cold |
| --- | ---: | ---: | ---: | ---: | ---: |
| HTTP control | 6.118 | 4.274 | 4.243 | 4.234 | 4.243 |
| HTTP incremental | 7.863 | 3.870 | 4.007 | 3.941 | 3.941 |
| HTTPS control | 18.981 | 11.235 | 12.918 | 11.316 | 11.316 |
| HTTPS incremental | 18.879 | 10.298 | 11.733 | 10.713 | 10.713 |

Medians were 7.1% and 5.3% lower than the control. Against the earlier 3.979 s and 11.934 s partition results the changes were 1.0% and 10.2%. Scheduling variance limits interpretation of small differences. HTTP reused 2,582–2,644 definitions per edit (23.0–23.3 MB of raw IR), HTTPS 3,489–3,578 (88.2–88.5 MB). Median LLVM emission was 162 ms and 351 ms, respectively. All eight executables in each sequence returned the expected exit codes. A separate verification run checked all six edited modules against full emission.

### Frontend dependency propagation

Temporary wall-clock probes measured the original compiler and the optimized compiler separately. Medians below are milliseconds across the same expression, branch and local edits. Frontend includes discovery, typing, HIR, MIR and semantic analysis. LLVM includes module-wide passes. The unit split includes metadata extraction and renumbering. Hashing measures SHA-256 cache keys for the LLVM text of all native units. Linking measures the final Clang invocation. These rows exclude native compilation, TLS provider preparation, cache I/O and other costs, so they do not add up to the CLI total.

| Stage (ms) | HTTP before | HTTP after | HTTPS before | HTTPS after |
| --- | ---: | ---: | ---: | ---: |
| Frontend | 3148 | 2049 | 7826 | 5377 |
| LLVM emission and global passes | 171 | 163 | 427 | 402 |
| Unit split | 60 | 53 | 267 | 277 |
| Unit key hashing | 38 | 38 | 237 | 247 |
| Final link | 313 | 312 | 450 | 491 |

A separate probe of the first HTTPS edit spent 2313 ms in the two return-loan and task signature passes and 1996 ms building and inferring suspension effects. Both repeatedly scanned stable bodies. Signature inference now revisits the producer and its callers, including conservative closure callers. Effect inference tracks actual reads of callable summaries, including latent task and cleanup dependencies. It builds per-site diagnostic facts after convergence. Unit tests compare both solvers with full iteration on the same MIR.

View analysis now joins sparse root maps, transfers single-successor states without a second copy and retains return states for reuse. Scope checks collect async scope owners in one scan. Post-drop verification uses liveness from the same MIR generation.

Final run with the temporary probes removed, using the original HTTP and generated HTTPS fixtures, GC, automatic daemon, native units and LLVM cache. Each edited binary was executed and returned its expected code.

| Fixture | Cold (s) | Expression | Branch | Local | Edit median | Previous median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| HTTP | 7.966 | 3.517 | 3.517 | 3.438 | 3.517 | 3.941 |
| HTTPS | 19.539 | 9.240 | 11.317 | 9.594 | 9.594 | 10.713 |

Each edit has one timing per run. Cold builds were slightly slower than in the prior incremental LLVM run. Separate compiler processes produced different generic type numbering even with the same previous binary and input, so raw IR hashes across processes are not a correctness oracle. The HTTPS branch still needs an additional native unit compilation.

## Incremental semantic summaries in the daemon

The daemon retains one successful generation of loan signatures before and after drop elaboration, plus post-drop scope escape proofs and suspension effects. A hit needs a replayable function, a stable dependency graph and matching concrete MIR for the phase. The loan solver also checks the initial parameter permissions, task type facts and return aliases, then invalidates callers that read a changed specialization. Calls through closures and dynamic dispatch are conservative misses. A failed analysis discards the generation.

Effects use the previous solver's reverse read graph, including latent task and cleanup dependencies. Changed boundary facts invalidate their body and transitive readers. Reordering the same concrete functions remaps task origins and graph indices. An incompatible layout or external contract map requires a fresh solve. Point effects are materialized only for CPU regions and parallel loops. The daemon still rebuilds global type, alias and contract inputs. Retaining the phase MIR and summaries increases resident memory.

The daemon's `stats` command exposes `loan_hits` (both phases combined), `reference_hits` (bodies with scope exits) and `effect_hits`. Set `TN_INCR_LOG=1` for per-phase counts. A separate `TN_VERIFY_SEMANTIC_CACHE=1` run compares loan and effect fixed points with full iteration and checks scope diagnostics against fresh analysis. This verification mode is deliberately excluded from the timings.

The same GC-enabled HTTP upload and generated HTTPS clients were built with the automatic daemon, native units and LLVM cache. The edits replace the first return with an expression, a branch on argument count and a local variable. Times are seconds from command invocation through linking. The initial build is excluded from the median. All four executables per fixture returned the expected 1, 9, 8 and 7 in sequence.

| Fixture | Compiler | Cold | Expression | Branch | Local | Edit median |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| HTTP | Previous, rerun | 7.035 | 3.688 | 3.697 | 3.731 | 3.697 |
| HTTP | Semantic cache | 8.424 | 3.770 | 3.305 | 3.353 | 3.353 |
| HTTPS | Previous, rerun | 19.702 | 8.749 | 10.884 | 9.088 | 9.088 |
| HTTPS | Semantic cache | 20.007 | 7.480 | 9.366 | 7.711 | 7.711 |

Relative to the historical 3.52 s and 9.59 s, the median dropped 4.7% and 19.6%. Against the rerun of the previous binary, the reductions were 9.3% and 15.2%. Each change was timed once for each binary, so small differences are sensitive to host load. Cold builds and the first HTTP edit took longer than the historical run. The HTTPS branch still required an extra native unit.

| Fixture | Loans per phase | Scope proofs, first / later | Effects, first / later |
| --- | ---: | ---: | ---: |
| HTTP | 210 | 1571 / 1628 | 0 / 1554 |
| HTTPS | 318 | 2184 / 2264 | 0 / 1965 |

The first edit got no effect hits in either fixture. The cache requires compatible concrete identities and external contracts before reusing task origins. Further optimization should instrument these rejection reasons and the cost of retaining the two MIR generations.

## First-edit effects and compact MIR phases

The first warm build materialized additional specialized bodies. HTTP grew from 2,583 to 2,645 bodies and HTTPS from 3,490 to 3,579. Both retained every previous concrete name and key. Neither external contracts nor external cleanup contracts changed. The old length check nevertheless rejected the entire effects snapshot.

The solver now maps each prior name and key to a unique current index. It remaps task origins and reverse edges even if insertion shifts existing indices. New symbols and lookups that can resolve to them are dirty, including cleanup callbacks with no previous edge. Removed or rebound symbols still force a full solve. The first edit reused 1,458 HTTP and 1,814 HTTPS summaries. Subsequent edits reused 1,554 and 1,965 respectively.

Lowering reports which raw bodies survived the final specialization round. Each loan phase stores appended locals and patches for changed statement lists relative to that raw MIR. Each patch gives the output length and the positions and values of inserted statements. Other positions consume raw statements in order. Unsupported mutations are cache misses. A separate verification run compared both loan phases, scope diagnostics and effect summaries with full recomputation on all six edits.

The intermediate build used compact phases and the growth-aware effects graph. The final build also shares the immutable incremental type candidate with an Arc, avoiding a deep copy of the entire frontend immediately before substituting the checker containing MIR-specific types. The exact-hit path still returns an owned frontend.

The following Windows runs use a fresh daemon and native cache directory per fixture with GC enabled. Each edit was timed once per binary. After each build the harness sampled the worker PID from `TN_INCR_LOG` using `Get-Process`. Private memory uses `PrivateMemorySize64` in MiB. Peak uses `PeakWorkingSet64` over the worker lifetime. These measurements include other daemon caches and allocator overhead and exclude child processes. Timings exclude memory sampling and the executable check.

| Fixture | Build | Cold s | Expression s | Branch s | Local s | Edit median s | Private MiB after each edit | Peak MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| HTTP | Previous | 6.227 | 3.133 | 3.196 | 3.166 | 3.166 | 387.3 / 458.0 / 513.4 | 597.3 |
| HTTP | Intermediate | 6.355 | 3.485 | 3.359 | 3.522 | 3.485 | 369.6 / 429.4 / 482.1 | 574.2 |
| HTTP | Final | 6.304 | 3.301 | 3.238 | 3.255 | 3.255 | 356.8 / 400.9 / 448.5 | 541.1 |
| HTTPS | Previous | 18.949 | 7.298 | 9.044 | 7.599 | 7.599 | 658.2 / 714.2 / 781.3 | 1104.3 |
| HTTPS | Intermediate | 19.014 | 7.469 | 9.412 | 7.569 | 7.569 | 610.2 / 661.4 / 730.9 | 1054.0 |
| HTTPS | Final | 18.979 | 7.687 | 8.969 | 7.461 | 7.687 | 584.9 / 638.7 / 707.0 | 1031.6 |

Final private bytes after the third edit fell by 12.6% for HTTP and 9.5% for HTTPS. Median times were below the historical 3.35 s and 7.71 s but 2.8% and 1.2% slower than the rerun of the previous binary. This sample demonstrates memory savings and effect reuse without establishing a speedup. The HTTPS branch still rebuilt an extra native unit.

## Longer edit sequence and native partition stability

The daemon already holds a semantic result with the checked frontend. Its private type cache now retains one metadata entry and uses that result only with a matching dependency key, parse lineage and compatible definitions. A missing or incompatible result forces a fresh check. Editor and other shared type caches keep their four full generations. Switching back to an older source revision in the daemon can now require another check.

For replayed bodies, the loan cache compares the stored phase patch directly against unchanged raw statement slices, inserted statements, block terminators and extra locals. Only misses rebuild patches. Read location maps feed separately recomputed initialization diagnostics. Loan and effect validation no longer traverses their entries.

In the original HTTPS conditional edit, the application-only library unit grew from 390 to 401 definitions. Ignoring renumbered metadata, all 390 original definitions matched. For one application unit and at least 1 MiB of application-only library IR, the splitter now co-locates disconnected components up to 128 KiB with the application, with a 512 KiB combined limit. Components are computed using edges in both directions after excluding shared and pinned functions. The previous partition remains the fallback. A second source of misses was a new checked multiplication or subtraction declaration in every unit. Each unit now receives only the LLVM intrinsics it references.

Run `./scripts/bench_frontend.ps1 -Automatic -LongEdits -Source <standalone-fixture> -Compiler <tn.exe>` in PowerShell 7 on Windows with the configured toolchain. This mode runs the generated programs and expects the HTTP or HTTPS test fixture with the early return and a ProcessContext named ctx. The output directory includes measurements.csv and diagnostics.log. Each fixture uses a single worker, a fresh incremental directory and GC. Timings cover invocation through linking. Memory sampling and program execution are outside the timer.

The first three edits are identical to the previous comparison. The next six repeat expression, conditional and local edits with new constants and operators. The expected exit codes are 1 for the initial build, then 9, 8, 7, 12, 13, 14, 15, 16 and 17. The initial build is excluded from the medians and totals. Each revision is timed once per binary.

| Fixture | Version | Cold s | First three median s | Nine median s | Worst s | Nine total s |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| HTTP | Previous | 6.214 | 3.201 | 3.355 | 4.957 | 32.671 |
| HTTPS | Previous | 19.812 | 7.547 | 7.547 | 15.506 | 86.124 |
| HTTP | Final | 6.076 | 3.257 | 3.199 | 3.264 | 28.812 |
| HTTPS | Final | 18.914 | 7.289 | 7.143 | 7.581 | 64.396 |

| Fixture | Version | Cold private MiB | Edit 1 | Edit 3 | Edit 6 | Edit 9 | Peak working set MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| HTTP | Previous | 279.3 | 360.4 | 451.3 | 494.3 | 499.6 | 590.4 |
| HTTPS | Previous | 476.6 | 584.5 | 705.3 | 747.3 | 765.9 | 1089.5 |
| HTTP | Final | 236.5 | 258.4 | 285.9 | 289.6 | 292.7 | 385.5 |
| HTTPS | Final | 419.7 | 475.0 | 477.0 | 489.7 | 494.4 | 823.3 |

| Fixture | Version | 1 ms | 2 ms | 3 ms | 4 ms | 5 ms | 6 ms | 7 ms | 8 ms | 9 ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| HTTP | Previous | 3056 | 3201 | 3355 | 4957 | 3524 | 3115 | 4920 | 3186 | 3357 |
| HTTPS | Previous | 7547 | 10552 | 7421 | 15328 | 7522 | 7604 | 15506 | 7288 | 7356 |
| HTTP | Final | 3264 | 3257 | 3209 | 3181 | 3129 | 3191 | 3199 | 3151 | 3231 |
| HTTPS | Final | 7289 | 7581 | 7162 | 6934 | 7143 | 7119 | 7173 | 6975 | 7020 |

All 18 edited builds reused native objects 0, 1 and 2 and rebuilt only the application. The previous run rebuilt all four units for edits 4 and 7 in both fixtures and rebuilt an extra library unit on HTTPS edit 2. A separate run with TN_VERIFY_SEMANTIC_CACHE=1 verified all edits against full recomputation. The three-edit HTTP median was essentially unchanged from the historical 3.255 s. The clearest improvements are retained memory and avoiding expensive outliers.

## Liveness profiling and propagation

The same nine edits were profiled with temporary timers on each worker, excluding the cold build. Values are medians in milliseconds. Resolution covers the module frontend through AST merging, including the resolver subrow. Type checking covers the incremental checker call. Preparation of its inputs is separate. Liveness is the median of the **per-edit sum** of its two passes. Drop verification is separate from elaboration.

| Stage | HTTP before | HTTP after | HTTPS before | HTTPS after |
| --- | ---: | ---: | ---: | ---: |
| Module resolution and merging | 31.8 | 29.3 | 42.3 | 40.5 |
| Resolver alone | 20.8 | 18.8 | 27.3 | 25.5 |
| Incremental checker preparation | 3.5 | 3.3 | 4.9 | 4.6 |
| Type checking | 33.7 | 31.3 | 62.1 | 64.7 |
| Liveness before drops | 54.3 | 28.4 | 88.9 | 47.7 |
| Liveness after drops | 66.4 | 32.3 | 194.4 | 74.1 |
| Both liveness passes | 122.6 | 60.8 | 282.0 | 121.8 |
| Drop elaboration | 19.5 | 19.4 | 45.3 | 45.8 |
| Drop verification | 34.3 | 32.4 | 60.0 | 61.4 |

Only liveness and its cache lifetime changed. Each newly live local propagates through predecessors until killed by a definition. The last-use scan reuses the statement operand buffer. The solver moves live sets into the result and releases stale results before allocating replacements. This keeps memory proportional to actual live facts and operands without retaining a second revision. A regression test covers self-assignment and an unreachable cycle and restores an inactive assertion in the multi-return test.

After timing each new liveness computation, the profiling build ran the previous solver independently on each function. All 47,610 HTTP and 64,422 HTTPS comparisons across the edits matched for live-in, live-out, first definition, declaring definition, last use, loop-carried locals and access regions. Neither the old solver nor the temporary instrumentation is present in the final benchmark binary.

### End-to-end results

The final release build repeated the preceding nine-edit sequence with fresh caches, the same standalone fixtures, GC and automatic daemon. The historical baseline is the previous nine-edit run. Each revision has one wall-clock sample per binary. All 18 edited executables returned their expected status. The three library units were hits on every edit.

| Fixture | Version | Cold s | Nine median s | Nine total s | Private MiB after edit 9 | Peak working set MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| HTTP | Previous | 6.076 | 3.199 | 28.812 | 292.7 | 385.5 |
| HTTP | Worklist | 7.967 | 2.990 | 26.950 | 289.2 | 381.7 |
| HTTPS | Previous | 18.914 | 7.143 | 64.396 | 494.4 | 823.3 |
| HTTPS | Worklist | 18.507 | 7.129 | 64.758 | 506.8 | 834.1 |

| Fixture | Metric | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| HTTP | Elapsed ms | 3051 | 3024 | 2990 | 2972 | 2940 | 2959 | 3013 | 2983 | 3018 |
| HTTP | Private MiB | 256.4 | 275.2 | 284.4 | 285.3 | 284.2 | 286.3 | 286.7 | 288.9 | 289.2 |
| HTTPS | Elapsed ms | 6894 | 6930 | 7129 | 7147 | 7120 | 6995 | 7452 | 7752 | 7339 |
| HTTPS | Private MiB | 472.9 | 470.4 | 486.7 | 482.7 | 491.8 | 491.8 | 500.5 | 501.5 | 506.8 |

The HTTP median fell 6.5%, with a slower cold build. HTTPS liveness fell 56.8%, but accounted for only about 4% of the previous full build median. The HTTPS median moved by 14 ms, total time rose 0.6% and final private memory rose 12.4 MiB. These end-to-end samples do not establish a consistent HTTPS speedup. Worker memory includes all caches and allocator retention.

## Return-flow dependencies and end-to-end profile

Temporary wall timers on the previous release build, medians in ms over
the nine warm edits. The frontend includes its semantic passes and LLVM
emission includes the three indented components below. Timings can overlap
and individual medians do not sum to the median build time.

| Stage | HTTP | HTTPS |
| --- | ---: | ---: |
| Frontend | 2109 | 4654 |
| Ownership | 43 | 108 |
| Alias and escape | 157 | 305 |
| Access and reference checks combined | 817 | 1884 |
| Storage | 52 | 121 |
| Contracts | 158 | 484 |
| Effects | 199 | 695 |
| LLVM emission | 185 | 459 |
| ↳ Function bodies | 69 | 88 |
| ↳ Global attributes | 6 | 18 |
| ↳ Debug info | 32 | 89 |
| IR partitioning | 59 | 235 |
| Object keys | 40 | 263 |
| Application IR write and Clang compilation | 451 | 937 |
| Link including PDB generation | 364 | 532 |
| Publish executable and copy PDB | 4 | 11 |
| Save cache and record result | 55 | 298 |

Link and PDB generation share one invocation. A separate instrumented
sample of the first three edits measured TLS preparation at 650 ms for
HTTPS. Within access and reference checking, the combined return-alias
and loan queries took 347 ms for HTTP and 659 ms for HTTPS. With reverse
dependencies they took 79 ms and 130 ms in the same three edits.

The solver reads one stable round, then merges contributions and schedules
callers of changed summaries. Constructor queries use exact instance names
where available. Ordinary queries use the union for the definition. Changes
to closure facts reschedule all indirect callers. Tests and
`TN_VERIFY_SEMANTIC_CACHE=1` compare the result with full rounds. The
dependency maps live only for the duration of the query.

Release build without temporary timers. The same nine source edits ran
in order with one daemon worker per fixture. Each edit rebuilt only native
unit 3. Every executable returned its expected exit code.

| Fixture | Solver | Cold s | Median s | Sum s | Final private MiB | Peak working set MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| HTTP | Previous | 7.967 | 2.990 | 26.950 | 289.2 | 381.7 |
| HTTP | Dependencies | 7.830 | 2.936 | 25.962 | 293.1 | 384.1 |
| HTTPS | Previous | 18.507 | 7.129 | 64.758 | 506.8 | 834.1 |
| HTTPS | Dependencies | 18.290 | 6.737 | 61.004 | 508.7 | 836.3 |

| Fixture | Metric | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| HTTP | Elapsed ms | 2989 | 2922 | 2991 | 2944 | 2971 | 2871 | 2651 | 2687 | 2936 |
| HTTP | Private MiB | 258.4 | 278.5 | 285.5 | 288.0 | 286.9 | 289.6 | 289.3 | 291.6 | 293.1 |
| HTTPS | Elapsed ms | 6660 | 6767 | 6744 | 6840 | 7271 | 6680 | 6634 | 6671 | 6737 |
| HTTPS | Private MiB | 475.9 | 476.2 | 485.8 | 489.8 | 496.3 | 495.7 | 500.9 | 505.9 | 508.7 |

Medians fell 1.8% for HTTP and 5.5% for HTTPS against the previous run.
The HTTP difference is small relative to run-to-run variability. Both
workers showed slightly higher final private memory and peak working set.
These worker metrics exclude child processes such as Clang and the linker.

## View roots, TLS preparation, application objects and effect contracts

Each row adds one change to the preceding build. The baseline comes from
the nine-edit return-flow run above. Each release binary used a fresh
incremental directory per fixture. The sequence starts with a cold build,
then replaces the same return statement with nine different expressions,
branches and local bindings. The harness checks the exit code after each
build. Times include the client, daemon and native toolchain. Memory is
the daemon's private allocation after edit nine and peak working set
over the full run, excluding the linker and Clang processes.

1. Replay root definitions and stores together. Observe stores before
   transfer and definitions after it. Coalesce pending CFG visits.
2. On Windows, retain one TLS plan per thread for ordinary local source
   trees. Watch the tree and its parent before validation. Check the
   canonical path, target, environment, working directory and build
   options before reuse. Fall back to full preparation on notification,
   watch failure, reparse points, UNC paths or prebuilt bundles. Other
   platforms continue to prepare on every build.
3. Compile the last application object concurrently with the earlier
   objects' cache checks. Keep link order and the monolithic fallback.
   Omit unused leaf constants and unused library declarations from
   application IR. Both cold builds improved in this sample. The warm
   medians changed by -1 ms and +23 ms, so the measurements do not
   establish an incremental speedup for this step.
4. Reuse unchanged post-drop aliases and negative results for point
   checks. Cache task classification and destructor facts by type within
   one revision. Preserve explicit contracts on calls and cleanup sites,
   leaving ordinary effect-free sites implicit. Recompute type-dependent
   facts and check declared ceilings on every request. The verification
   mode compares the complete effect report to a dense, uncached build.

| Fixture | Cumulative change | Cold s | Median s | Sum s | Final private MiB | Peak working set MiB |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| HTTP | Previous | 7.830 | 2.936 | 25.962 | 293.1 | 384.1 |
| HTTPS | Previous | 18.290 | 6.737 | 61.004 | 508.7 | 836.3 |
| HTTP | View roots | 7.947 | 2.838 | 25.584 | 293.2 | 382.8 |
| HTTPS | View roots | 17.833 | 6.864 | 62.096 | 505.3 | 833.3 |
| HTTP | TLS plan | 7.394 | 2.878 | 25.963 | 291.3 | 382.4 |
| HTTPS | TLS plan | 17.820 | 6.115 | 55.874 | 505.9 | 833.4 |
| HTTP | Native | 7.006 | 2.877 | 26.855 | 290.0 | 381.8 |
| HTTPS | Native | 17.106 | 6.138 | 56.138 | 510.5 | 837.6 |
| HTTP | Effects | 6.690 | 2.754 | 25.380 | 271.3 | 365.3 |
| HTTPS | Effects | 15.737 | 5.329 | 49.366 | 468.3 | 796.5 |

| Fixture | Stage | Metric | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| HTTP | Previous | ms | 2989 | 2922 | 2991 | 2944 | 2971 | 2871 | 2651 | 2687 | 2936 |
| HTTP | Previous | private MiB | 258.4 | 278.5 | 285.5 | 288.0 | 286.9 | 289.6 | 289.3 | 291.6 | 293.1 |
| HTTPS | Previous | ms | 6660 | 6767 | 6744 | 6840 | 7271 | 6680 | 6634 | 6671 | 6737 |
| HTTPS | Previous | private MiB | 475.9 | 476.2 | 485.8 | 489.8 | 496.3 | 495.7 | 500.9 | 505.9 | 508.7 |
| HTTP | View roots | ms | 2944 | 2768 | 2880 | 2838 | 2787 | 2963 | 2842 | 2799 | 2763 |
| HTTP | View roots | private MiB | 264.1 | 268.4 | 284.4 | 287.0 | 291.3 | 288.7 | 291.1 | 292.4 | 293.2 |
| HTTPS | View roots | ms | 6959 | 6919 | 6674 | 6629 | 6771 | 6686 | 7018 | 7576 | 6864 |
| HTTPS | View roots | private MiB | 474.1 | 473.9 | 485.9 | 489.7 | 492.1 | 496.0 | 498.1 | 504.5 | 505.3 |
| HTTP | TLS plan | ms | 2902 | 2910 | 2903 | 2867 | 2828 | 3023 | 2878 | 2798 | 2854 |
| HTTP | TLS plan | private MiB | 263.2 | 275.6 | 282.6 | 285.0 | 290.2 | 290.9 | 290.8 | 289.9 | 291.3 |
| HTTPS | TLS plan | ms | 5952 | 5893 | 6115 | 6012 | 5929 | 6321 | 6128 | 6485 | 7039 |
| HTTPS | TLS plan | private MiB | 475.1 | 474.5 | 484.4 | 488.2 | 494.3 | 496.4 | 499.5 | 504.3 | 505.9 |
| HTTP | Native | ms | 2849 | 2816 | 3121 | 2877 | 3523 | 2830 | 3084 | 2834 | 2921 |
| HTTP | Native | private MiB | 255.8 | 267.4 | 283.7 | 286.1 | 288.8 | 291.2 | 291.5 | 289.2 | 290.0 |
| HTTPS | Native | ms | 6944 | 5964 | 6030 | 6044 | 6267 | 6407 | 5982 | 6138 | 6362 |
| HTTPS | Native | private MiB | 461.8 | 472.7 | 489.4 | 491.0 | 499.1 | 500.9 | 504.0 | 507.8 | 510.5 |
| HTTP | Effects | ms | 2721 | 2754 | 2981 | 2645 | 3168 | 2741 | 2780 | 2857 | 2733 |
| HTTP | Effects | private MiB | 244.8 | 255.6 | 268.5 | 266.9 | 268.0 | 269.8 | 267.9 | 270.8 | 271.3 |
| HTTPS | Effects | ms | 5499 | 5607 | 5476 | 5313 | 5325 | 6308 | 5242 | 5267 | 5329 |
| HTTPS | Effects | private MiB | 437.8 | 439.6 | 449.0 | 451.2 | 457.7 | 458.5 | 462.0 | 466.1 | 468.3 |

All 72 timed edits rebuilt only application unit 3 and returned the expected
exit code. The final release also passed a separate 18-edit run with
TN_VERIFY_SEMANTIC_CACHE=1, including fresh TLS plan comparisons for all
nine HTTPS edits. Against the previous baseline, median times fell 6.2%
and 20.9%, while nine-edit totals fell 2.2% and 19.1% respectively.
The HTTP total reflects slower individual edits, including edit 5.
The selected suites passed 1,183 distinct tests, counting the analysis
library once and including the HTTPS URL client integration case.

## Deferred compiler optimizations

Compiler tuning is paused while library work resumes. The last Windows
release run is the comparison point for a future investigation.

| Fixture | Median edit | Nine edits | Cold build | Final private | Peak working set |
| --- | ---: | ---: | ---: | ---: | ---: |
| HTTP | 2.754 s | 25.380 s | 6.690 s | 271.3 MiB | 365.3 MiB |
| HTTPS | 5.329 s | 49.366 s | 15.737 s | 468.3 MiB | 796.5 MiB |

### When work resumes

- [ ] **Repeat the profile first.** Time semantic passes, LLVM emission,
  partitioning, hashing, Clang, linking and PDB publication on the current
  compiler. Earlier phase timings predate the last four changes. Investigate
  slow individual edits before choosing a new optimization.
- [ ] **Semantic analysis.** Measure why unchanged bodies miss the loan and
  effect caches. Investigate narrower invalidation for indirect calls and
  reuse of view-root states. Compare diagnostics against full recomputation
  after changes to callees, closures, types and cleanup paths.
- [ ] **LLVM and native objects.** Measure the cost of assembling, scanning
  and hashing unchanged IR. Evaluate per-unit fragments and dependency-based
  keys that include debug metadata, global constants and target settings.
  Parallel Clang startup alone showed no clear warm-build gain.
- [ ] **Link and debug information.** Separate linker time from PDB work
  where tooling allows it. Evaluate incremental linking on supported targets
  and verify symbol resolution, source locations and recovery from stale files.
- [ ] **TLS and retained memory.** Evaluate reliable provider invalidation
  outside Windows, retaining full validation whenever change tracking is
  uncertain. Measure cache growth over longer edit runs and project switches
  before introducing eviction.

### Comparison protocol

Replay the [same nine edits](#longer-edit-sequence-and-native-partition-stability)
on both fixtures. Alternate baseline and candidate runs, use fresh incremental
directories and keep the cold build separate. Record median, total, individual
outliers, object misses, final private memory and peak working set. Measure
child processes separately. Check every executable's exit code and run
TN_VERIFY_SEMANTIC_CACHE=1 separately from timed samples. Treat changes within
run-to-run variation as inconclusive.
