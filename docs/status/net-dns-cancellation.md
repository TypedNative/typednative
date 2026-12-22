# Explicit DNS cancellation â€” implementation and acceptance

Date:2026-12-04. Contract: approved [DNS-C1 design](../design/net-dns-cancellation-design.md) revision1, Phase51 revision62 section2.47. **Implementation and acceptance complete. The prepared-provider Windows gate and Windows/Linux O0/O2 GC/no-GC matrices pass.**

## Behavior

The six NetAuthority.resolve_dns* methods use a private c-ares channel per query. They implement blocking and canonical cold async operations with one absolute deadline and the existing authority/token/ownership contracts. The existing resolve* family keeps system resolution (hosts/NSS/Windows naming policy) and its documented active-result abandonment. There is no silent backend fallback.

The new family issues absolute ASCII/A-label A/AAAA DNS lookups without hosts/NSS, local aliases, search suffixes or address-sorting probes. Numeric unscoped IPv4/IPv6 needs no query. It uses the pinned provider's DNS reserved-name behavior (including localhost/onion), rather than adding a system-resolver fallback. No address-order equality with system resolution is promised. Error/result types and numeric port/scope decoding are shared with existing std.net.

Both families share exactly4 workers and16 queued jobs. An explicit active query observes a native stop notice; its worker cancels/destroys the private channel, closes provider sockets, drains Windows wait callbacks and releases native buffers without waiting for a DNS answer. Dropping a started Task requests the same cleanup; cold constructors are inert. A cancelled channel cannot affect siblings. No worker retains managed input/output/token pointers. Application code and destruction remain on the executor thread; provider callbacks perform native bookkeeping only.

This is local cancellation: already-sent packets and remote/shared DNS server work cannot be revoked. The system family still has its original limitation, and stalled legacy calls can occupy their shared pool slots. Signaled-token API return latency and observed native teardown latency are measured separately; neither is inferred solely from callback absence.

## Dependency, source and environment

c-ares1.34.9 (MIT), official archive SHA256 **9364b70a12eb59a06830fb488d9357f90100dff0d98b23ea3593a183d43e6f2f**. The vendored143-file bundle includes original upstream C/H/license files, pinned source list and platform configuration. Native builds use clang plus a static archiver, never downloads/configure/CMake or an incidental installed c-ares. Source/config/output checksums validate cache reuse, and dependency validation precedes executable-cache reuse. Legacy net/std.context imports do not activate c-ares. Missing/unsupported provider preparation is explicit E0803 rather than system fallback.

Supported acceptance platforms: native Windows x64/MSVC and Linux x64/glibc through WSL tn-linux and the existing Zig compiler toolchain. Linux scope is the27 relevant DNS/net/TLS/async/provider binaries and the corpus, not a full Linux Rust-workspace gate or other OS/architectures.

Final source parent **a1ee4448db547042f421bd78387b9f7bf2cc485b**. `target/net-dns-cancel/acceptance-source` overlays the exact own-path whitelist. The shared runtime-c/lib.rs is a sanitized own delta on that parent; concurrent Unix-permission changes in ROOT lib.rs/stdlib.rs, analysis/members.rs, os_fs_unix_mode.rs and docs/status/phase-51.md remain excluded and preserved. Provider149 and public14 handoff bytes were verified; subsequent main fixture corrections are separately recorded. `acceptance-inputs.json` records the first snapshot; `corrected-inputs.json` records the two test-only GNU/Scratch corrections. Product source and the frozen compiler are unchanged by those fixture corrections.

The earlier Windows compiler `tn-final.exe` had SHA256 **69748caceffae7068a5a502aafb0d045ac49bfb189d0290088c0c05bc7ba8045**. After that executable became unavailable, the same isolated product source was rebuilt as `tn-final-recovered.exe`, SHA256 **773087d6fd879c3d15178fea06909473ce437be8e778ff5fce27b3baa957a289**; fresh recovery ledger used that binary; Cargo nextest rebuilt the same product source for its test graph. The actual complete-gate compiler is frozen separately as `tn-delivery.exe`, SHA256 **00b19386cb2a7c1b8423685d3bdb7bf4c29ce91b357697fa7d770e9ca0386af4**. Final ledger and final benchmark artifacts use this actual gate compiler. Binary reproducibility or a cause for the differing executable hashes is not claimed. Linux compiler hash is printed by each runner. Windows TEMP/TMP/TMPDIR, Scratch, Cargo/Zig/native caches are below this checkout; native backslash Scratch paths are retained. Global TN_INCR_DIR/TN_TARGET_DIR overrides are absent so workspace assertions retain their contract. No antivirus, security, resolver, global environment or WSL configuration was changed. Linux scratch/provider copies live on private ext4 paths. TLS uses the existing pinned provider and the original application verification times/deadlines.

The controlled DNS override and stats exist only in native fragments compiled with TN_TEST_DNS_CARES=1. Production contains neither; selected fragment text and provider identity enter program/runtime cache keys. Receipt files and local DNS server coordination belong to test support only.

## Acceptance results

| Check | Result | Evidence under target/net-dns-cancel |
| --- | --- | --- |
| Workspace build/check/clippy/fmt/doctests | Pass | recovered-build/check/clippy/fmt/doctests.log/.exit |
| Actual nextest-context DNS/TLS preparation | 2/2 pass; four modes each | recovered-provider-preparation.log/.exit |
| Complete Windows nextest | 2914/2914 pass; one existing ignored benchmark | accepted-nextest-final.log/.exit |
| Windows native cancellation, O0/O2 | 10 modes each pass | accepted-nextest-final.log; runtime-c::net_dns_cancel |
| Windows public O0/O2 GC/noGC | 5/5 tests, including the unchanged isolated wire test | accepted-nextest-final.log; driver::net_dns_cancel |
| Windows corpus |2475 passed,0 failed (check-only) | recovered-corpus-windows.log/.exit |
| Linux27 relevant suites | 127/127 across27 binaries after explicit legacy-stub two-test correction | linux-summary.json; linux-evidence/; linux-legacy-final.log/.exit |
| Linux public O0/O2 GC/noGC | 5/5 public tests, including O0/O2 GC/noGC matrices | linux-evidence/driver-net_dns_cancel.log/.exit |
| Linux corpus |2475 passed,0 failed (check-only) | recovered-linux-corpus.log/.exit; linux-evidence/corpus.log |
| Final compiler ledger/audit | OPEN5/DRIFT0/REGRESSION0/ok249; exits0 | ledger-delivery.log/.exit; audit-delivery.log/.exit |
| Independent review | HOSTALIASES P2 fixed; no remaining actionable finding in reviewed scope | recovered-review.md (historical red/green logs removed by cleanup) |
| ECS reachable LLVM | 20/20 identical; exact outputs/counters match | benchmark-recovery/manifest.json; prepare/refresh evidence |
| ECS runtime timing | 51 randomized triplets for each20 cases/modes; median_after_before_ratio=0.903..1.029; median_control_ratio=0.938..1.036; paired_after_before_median=0.879..1.031 | benchmark-recovery/triplet-results.json |
| Final status self-test/check and index/source verification | Pass;181 own paths, foreign work excluded | status*.log/.exit; source-audit.json; staged-inputs.json |

Native tests prove server receipt of A/AAAA before cancellation, actual socket closure, all4 channels concurrently reused before old replies are released, no late callback, queued/unadmitted Drop, native init/allocation rollback, independent siblings, external deadline, UDP truncation/TCP, NXDOMAIN, mixed legacy/explicit admission and100 completion/cancel races. The <2ms signaled API p99 assertion is unchanged; coarse observed teardown timing is logged separately.

Public tests exercise all six signatures, token loan/move rejection, CPU await rejection, numeric/ASCII/label-length/trailing-dot validation, authority denial, token-over-deadline precedence, captured native errors, exactly-once conversion guard disposal, cold factories, forced GC of parked frames retaining class payload73, and no-GC native/result/frame balance. The controlled wire gate waits for all four queries on the server before cancellation and releases only fresh siblings while original replies remain held. TLS compatibility and legacy DNS oracles are unchanged. `tn test tests` is a check-only corpus sweep; executable output assertions are covered by the full Windows gate and dedicated Linux public matrices.

## Retained intermediate failures and corrections

- Baseline lacked the six methods (six E2801) and new native entry. Scoped red controls precede implementation. Provider initially fails ares.h linkage before lazy build support; dependency/cache/activation negative controls ran before implementation acceptance.
- Omitting ares_cancel plus ares_destroy in a private source copy fails the real live-socket getsockopt assertion. Restoring exact source returns green. No public or legacy assertion/deadline was relaxed.
- Public native conversion guard omission fails its ownership counter. A restore initially reused an older Cargo artifact after copying an old timestamp; touching restored source forced a fresh verified green rebuild.
- Expected-output CRLF normalization, dormant no-GC collector reference and class storage E2004 were fixture errors. GC fixtures still force collection and hold traced class roots; no-GC fixtures use value structs and allocation balance. These were historical fixture failures, distinct from final results.
- Replies released to cancelled Windows UDP clients produce ConnectionReset/ConnectionRefused at the local server. The fixture continues on those expected closed-client errors and has a regression proving a later healthy request still succeeds. Paired TCP/UDP ephemeral binding retries32 private candidate ports on documented address/permission collisions; global settings are unchanged.
- Independent review demonstrated HOSTALIASES rewriting the absolute single-label name alias to redirected.test. The new regression fails before NOALIASES and passes after it, at both optimizations. NOSEARCH, DNS-only lookups and NOSORT remain enabled.
- One new manual paragraph contained a CP1252 dash mixed into UTF8; changing only that byte restores the unchanged manual comparison test (`manual-utf8-replay.log/.exit0`). The corrected full attempt containing that documentary failure was stopped for the final all-green replay. An old ignored async-task environment script became unavailable; the per-run environment now defines its settings directly and uses the task-owned pinned TLS source, with fresh actual-context preparation. No global settings or provider/application semantics changed.
- The first Linux runner selected Cargo's tn unit-test executable instead of the compiler. Metadata selection now explicitly excludes profile.test for driver-tn; the historical failure was Unrecognized option O.
- First latest-source Linux native fixture included system headers before _GNU_SOURCE; moving the feature macro before its first header restores declarations. Parallel public matrix tests reused one per-process Scratch tag, overwriting input/output and deleting the sibling's build directory; distinct tags fix the collision. Windows full attempt was deliberately interrupted to freeze these corrected test files; no product source changed. The corrected gates retain their original concurrency, expectations and bounds.

### Artifact recovery

The owner paused cleanup and confirmed preserving this task after the frozen Windows compiler, benchmark executables/helpers, tools and several earlier raw logs became unavailable. Historical measurements above and in AGENTS are not new executions, and removed logs are not claimed to remain available. All7963 snapshot input paths were checked; no unowned tracked source differs from committed a1ee4448. The report is an added documentary input. Fresh evidence is under recovered-* / accepted-nextest and the surviving ext4 Linux logs.

Portable [Strawberry Perl5.40.5.1](https://strawberryperl.com/releases.json) and [JOM1.1.4](https://download.qt.io/official_releases/jom/jom_1_1_4.zip.mirrorlist) were restored only under target/net-dns-cancel/tools, with SHA2566619fe7eeef921ccddb4aac3972fb602a0c690a3074205b863ade998d7bc79a6 and d533c1ef49214229681e90196ed2094691e8c4a0a0bef0b2c901debcb562682b. Application TLS clocks/deadlines are unchanged. The per-run environment is self-contained.

The latest Linux legacy conversion fixture initially failed E4904: its renamed native declarations gained test_dns_resolve_dns, but its standalone C stub lacked that symbol. Adding a forwarding stub preserves every existing conversion/drop oracle; corrected Linux replay2/2 passes. The complete Windows gate includes this fixture correction. Fresh bounded review is in recovered-review.md; the original HOSTALIASES P2 is resolved, with ROOT/snapshot hashes matching.

The recovered complete Windows attempt failed the holdtimeout1.test >=2 receipt assertion after exact expected stdout matched. Expiry before dispatch is compatible with TimedOut; stdout alone does not prove an active channel. The failure occurred with compiler-heavy corpus sweeps running, which is evidence of concurrent load, not proof of its cause. The nextest configuration now reserves its entire runner pool for this public wire test and native DNS latency suite, matching the existing millisecond loopback override. Both250ms deadlines, every receipt/retransmission/output assertion and internal four-query concurrency are unchanged. Independent scheduling review found no material concern; the fresh complete2914/2914 run passes the unchanged assertions. This controlled pass does not establish a definitive cause for the first failure. The first attempt is retained separately as recovered-nextest-attempt1.log/.exit:2913 passed/1 failed,1140.421s.

The second complete recovered Windows attempt finished2913/1 in1293.031s: DNS tests all passed, but the old runtime-c::rwlock overlap oracle reported torn=0, max_readers=1/overlap=0 and a=b=3000. Its primitive functions and fixture fragments are byte-identical to committed baseline a1ee4448. Reconstructed candidate C exactly matches the failed generated source. Fresh isolated baseline5/5 and candidate5/5 controls pass; a private sequential-reader-launch control reproduces the same overlap failure with the unchanged shared primitive, while a separate exclusive-read mutation is also rejected by the unchanged oracle. Evidence: rwlock-controls.log/.exit0 and rwlock-controls/results.json. These controls establish scheduling dependence, not a definitive cause for the observed full-run failure. The nextest profile now reserves its runner pool for this native overlap test too; no lock implementation, fixture, spin bound, thread count or assertion changed. Independent bounded metadata/control review found no material concern. The failed complete attempt remains recovered-nextest-attempt2.log/.exit; the third complete2914/2914 run passes all unchanged oracles.

## ENG-6 delivery record

```yaml
spec_ref: "Phase51 rev62 section2.47, frozen; approved DNS-C1 design rev1"
files_changed:
  - path: ".config/nextest.toml"
    why: "Reserve the nextest runner pool for DNS wire/deadline/latency and native reader-overlap observations, preserving all internal concurrency and pass criteria."
  - path: "AGENTS.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "crates/codegen-llvm/src/lib.rs"
    why: "Prepare and link the provider only for explicit native DNS use, with complete dependency/cache identity."
  - path: "crates/codegen-llvm/src/runtime.rs"
    why: "Prepare and link the provider only for explicit native DNS use, with complete dependency/cache identity."
  - path: "crates/driver/src/pipeline.rs"
    why: "Prepare and link the provider only for explicit native DNS use, with complete dependency/cache identity."
  - path: "crates/driver/tests/net_dns_cancel.rs"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "crates/link/src/cares_provider.rs"
    why: "Prepare and link the provider only for explicit native DNS use, with complete dependency/cache identity."
  - path: "crates/link/src/lib.rs"
    why: "Prepare and link the provider only for explicit native DNS use, with complete dependency/cache identity."
  - path: "crates/link/tests/cares_provider.rs"
    why: "Prepare and link the provider only for explicit native DNS use, with complete dependency/cache identity."
  - path: "crates/resolve/src/std_net_dns.tn"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "crates/resolve/src/std_net_dns_async.tn"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "crates/runtime-c/src/lib.rs"
    why: "Own and terminate private DNS channels under shared admission without changing legacy system resolution."
  - path: "crates/runtime-c/src/net_async_stubs.c"
    why: "Own and terminate private DNS channels under shared admission without changing legacy system resolution."
  - path: "crates/runtime-c/src/net_dns.c"
    why: "Own and terminate private DNS channels under shared admission without changing legacy system resolution."
  - path: "crates/runtime-c/src/net_dns_cares.c"
    why: "Own and terminate private DNS channels under shared admission without changing legacy system resolution."
  - path: "crates/runtime-c/tests/net_dns_cancel.c"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "crates/runtime-c/tests/net_dns_cancel.rs"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "crates/test-support/src/dns_stub.rs"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "crates/test-support/src/lib.rs"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "docs/IMPLEMENTATION_PLAN.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "docs/design/README.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "docs/design/net-dns-cancellation-design.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "docs/plans/CHANGELOG.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "docs/plans/README.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "docs/plans/net-dns-cancellation-plan.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "docs/plans/phase-51-os-filesystem-process-library.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "docs/status/net-dns-cancellation.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "manual/09-stdlib.md"
    why: "Record approved contract, adoption, execution evidence, compatibility and delivery status."
  - path: "tests/net_dns/api_surface.tn"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "tests/net_dns/no_gc_balance.expected"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "tests/net_dns/no_gc_balance.tn"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "tests/net_dns/parallel_suspend.tn"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "tests/net_dns/public_contract.expected"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "tests/net_dns/public_contract.tn"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "tests/net_dns/token_loan.tn"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "tests/net_dns/wire_cancel.tn"
    why: "Verify actual wire cancellation, lifetime, authority, cold Tasks and optimization/GC behavior."
  - path: "third_party/cares/.gitattributes"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/README.md"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/SHA256SUMS"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/ares_config-linux.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/AUTHORS"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/LICENSE.md"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/RELEASE-NOTES.md"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/include/ares.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/include/ares_build.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/include/ares_dns.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/include/ares_dns_record.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/include/ares_nameser.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/include/ares_version.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/Makefile.inc"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_addrinfo2hostent.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_addrinfo_localhost.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_android.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_android.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_cancel.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_close_sockets.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_conn.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_conn.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_cookie.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_data.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_data.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_destroy.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_free_hostent.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_free_string.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_freeaddrinfo.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_getaddrinfo.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_getenv.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_getenv.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_gethostbyaddr.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_gethostbyname.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_getnameinfo.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_hosts_file.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_inet_net_pton.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_init.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_ipv6.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_library_init.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_metrics.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_options.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_parse_into_addrinfo.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_private.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_process.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_qcache.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_query.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_search.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_send.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_set_socket_functions.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_setup.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_socket.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_socket.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_sortaddrinfo.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_strerror.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_sysconfig.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_sysconfig_files.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_sysconfig_mac.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_sysconfig_win.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_timeout.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_update_servers.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/ares_version.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/config-dos.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/config-win32.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_array.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_htable.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_htable.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_htable_asvp.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_htable_dict.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_htable_strvp.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_htable_szvp.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_htable_vpstr.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_htable_vpvp.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_llist.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_slist.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/dsa/ares_slist.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event_configchg.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event_epoll.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event_kqueue.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event_poll.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event_select.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event_thread.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event_wake_pipe.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event_win32.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/event/ares_event_win32.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_array.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_buf.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_htable_asvp.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_htable_dict.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_htable_strvp.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_htable_szvp.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_htable_vpstr.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_htable_vpvp.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_llist.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_mem.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/include/ares_str.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/inet_net_pton.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/inet_ntop.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_create_query.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_expand_name.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_expand_string.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_fds.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_getsock.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_a_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_aaaa_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_caa_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_mx_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_naptr_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_ns_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_ptr_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_soa_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_srv_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_txt_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/legacy/ares_parse_uri_reply.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/record/ares_dns_mapping.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/record/ares_dns_multistring.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/record/ares_dns_multistring.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/record/ares_dns_name.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/record/ares_dns_parse.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/record/ares_dns_private.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/record/ares_dns_record.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/record/ares_dns_write.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/str/ares_buf.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/str/ares_str.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/str/ares_strsplit.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/str/ares_strsplit.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/thirdparty/apple/dnsinfo.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_iface_ips.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_iface_ips.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_math.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_math.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_rand.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_rand.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_threads.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_threads.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_time.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_timeval.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_uri.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/util/ares_uri.h"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/c-ares-1.34.9/src/lib/windows_port.c"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/manifest.json"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "third_party/cares/sources.txt"
    why: "Pin offline provider source, license, configuration and checksums without checkout text conversion."
  - path: "crates/driver/tests/net_dns.rs"
    why: "Supply the added renamed native declaration in the legacy conversion fixture without changing its assertions."
  - path: "docs/design/net-provider-design.md"
    why: "Reconcile historical DNS and event deferrals with the adopted explicit DNS and async contracts."
invariants_preserved: [legacy_system_resolution, shared_four_worker_sixteen_queue_bound, cold_Tasks, borrowed_token_lifetime, native_only_worker_storage, captured_error_payloads, per_query_cancellation, authority_checks, application_TLS_verification_time, original_deadlines, frozen_C_backend]
spec_gaps_found: []
tests_added: [pinned_provider_validation_and_cache_repair, lazy_dependency_activation, native_real_query_teardown, concurrent_worker_capacity_recovery, shared_legacy_explicit_pool, completion_cancellation_races, absolute_names_without_HOSTALIASES, public_six_method_contract, GC_frame_roots, no_GC_balance, conversion_guard_negative_control, controlled_UDP_TCP_server]
commands_run:
  - cmd: "workspace build/check/clippy/fmt/doctests"
    result: pass
    note: "Own source on committed a1ee4448; LLVM development gate and frozen C build retained."
  - cmd: "complete prepared-provider Windows nextest and corrected Linux27-suite replay"
    result: pass
    note: "Summary [1326.186s] 2914 tests run: 2914 passed (46 slow), 1 skipped; Linux27/127 and both corpora2475/0; original clocks/deadlines retained."
  - cmd: "reverify_gaps.py --tn ../tn-delivery.exe; audit_consolidate.py"
    result: pass
    note: "OPEN5 DRIFT0 REGRESSION0 ok249; each execution recorded in AGENTS."
metrics_exceeded:
  - rule_id: ENG-3.1/ENG-3.4
    value: "Channel lifecycle and wait-state routines have multiple platform/error branches; provider build/cache publication is one coherent operation."
    justification: "One canonical owner retains process/cancel/destroy, descriptor snapshot and atomic cache publication invariants; splitting by branch would obscure cleanup. Reviewed and covered by independent protocol/ownership/negative controls."
open_risks: [legacy_system_lookup_active_abandonment, remote_DNS_work_not_revocable, pinned_provider_security_upkeep, other_platforms_unvalidated]
```

Final complete-gate compiler SHA256: `00b19386cb2a7c1b8423685d3bdb7bf4c29ce91b357697fa7d770e9ca0386af4`. Summary [1326.186s] 2914 tests run: 2914 passed (46 slow), 1 skipped. Timing uses the actual frozen gate compiler; earlier773 artifacts are historical and retained separately.

Timing interpretation: all20 reachable LLVM, semantic output and counter comparisons match. The51-triplet after/before medians range0.903–1.029 (paired0.879–1.031), with identical-before A/A medians0.938–1.036. Many work sections are only a few milliseconds; the small slower medians are of the order also observed in the controls. This is not a causal speedup or DNS-throughput claim.

Concurrent-work preservation: the unrelated untracked os_fs_unix_mode.rs changed during the long validation (21:10 local), outside the immutable acceptance source. The initial staging guard detected that change before touching the index. Its latest contents were preserved and excluded; the staging operation records live foreign hashes without writing those working files; only the181 exact frozen index blobs enter the commit.

Pinned-source hygiene: third_party/cares uses -text so Git preserves exact source/configuration bytes, including CRLF metadata. The unmodified offline configure-generated ares_config-linux.h also contains trailing macro-value spaces. Plain git diff --check reports those retained bytes; no checksum was rewritten. Staged/source comparison verifies every pinned blob byte-for-byte. The own-code whitespace check recognizes CRLF per command and excludes only that generated header plus the exact upstream LICENSE.md (Markdown hard-break spaces) and RELEASE-NOTES.md (final blank line). All three exceptions remain byte-identical to pinned inputs; no global Git setting changes.

The parallel session subsequently added Phase51 revision63 Unix permissions to the ROOT phase banner, changelog, index and roadmap while retaining the approved DNS revision62. These four shared-document additions are preserved in the working tree and excluded from the DNS commit, alongside the existing shared runtime delta. Their current hashes join foreign-current-preservation.json. Status verification below runs against the immutable accepted revision62 views; every staged shared-document blob is checked against that source rather than the concurrently advancing ROOT.

Because the parallel session continues editing its own files, live working-file hashes can advance during verification. The read-only verifier records those advances instead of treating them as product regressions. Every committed blob must still match the immutable accepted source, and all unrelated paths remain excluded from the index. Shared Markdown indexes/logs and the shared runtime use only their frozen DNS delta in this commit; their newer ROOT additions remain untouched.
