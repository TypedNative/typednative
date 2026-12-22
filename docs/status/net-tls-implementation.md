# TLS client/server integration — 2026-11-30

**Implemented and validated on Windows and Linux.** Client/server TLS1.3 is integrated over generic
`Transport<E>`, retaining the immutable application-supplied verification timestamp. Both GC modes, the full Windows workspace and matching-source Linux acceptance pass.

**Follow-up status (2026-12-02):** WRITE-TUPLE-FIELD-ARG was subsequently fixed in `9f2f4e47`; see the [tuple delivery](tuple-write-field-arg.md). IO-CODEC-OWNING-INPUT was open at this TLS snapshot; its owning-input correction and GC/no-GC acceptance are recorded in the [codec delivery record](io-codec-owning-input.md), including full-gate provider-build timeouts and successful TLS replays. Historical TLS counts, hashes and results below retain their original scope.

**Subsequent gate:** the [prepared-provider gate record](net-prepared-provider-gate.md) records the fresh full Windows run with Perl/JOM and a nextest-primed provider cache. Historical acceptance and failure records below retain their original scope.

## Contract and provider

The public contract remains [TLS specification revision 1](../plans/net-tls-specification.md),
owned by Phase51 §2.32. Explicit roots/certificates, DNS identity/SNI and ALPN are supported.
There is no OS verification-clock fallback or automatic trust import. TLS opens no socket
and obtains no authority. mTLS, resumption, HTTP and async remain outside this profile.

OpenSSL **3.5.9 LTS** uses per-verification-context application time installed **before path
construction**. The [offline bundle](../../third_party/tls/README.md) records exact upstream
checksums, notices, build tools/profile, installation layout and update procedure. Sources
are unchanged upstream bytes; builds and runtime never download dependencies. Semantic module
identity activates TLS through imports/aliases/reexports. TCP-only builds avoid its fingerprint,
native compilation and links. Native caches include source, configuration and tool identities.

Mbed TLS 4.1.2 was a feasibility candidate. Its unconditional 64KiB TLS1.3 certificate-list
rejection and 16-bit reassembly length cannot meet the frozen larger input bounds without a
fork. Selecting a conforming alternate provider is INTERNAL under TLS.6.3; no public rule changed.

## Ownership, limits and failure behavior

The native pump owns provider state and retry buffers; language pointers are borrowed only
synchronously inside GC brackets. Immutable checked configurations retain independent native
references. Secret buffers and provider state are released/wiped on cleanup. The stream owns
one array slot containing T, allowing consuming close without experimental partial moves.
Opaque owning E is forwarded through try-else extraction; implicit match payloads stay borrowed.

The wrapper preserves the original token and absolute deadline through every partial transport
operation. Native checkpoints cover buffered/coalesced messages and bracket bounded crypto
work. TLS failure poisons the stream, including stopped operations; terminal checks precede
empty/no-work shortcuts. Fatal alerts are best-effort drained without replacing the original
error. Shutdown irrevocably disables writes, sends close_notify and shuts down underlying output;
consuming close performs no TLS I/O and preserves the transport close error.

An inbound BIO preflight authenticates initial TLS1.3 records using provider EVP primitives and
internal handshake traffic-secret callbacks, enforcing cumulative decoded message/certificate
bounds before OpenSSL accumulates a complete peer handshake message. Secrets are never logged
or exposed. OpenSSL independently authenticates the protocol/Finished. Regression cases include
HelloRetryRequest, KeyUpdate, coalesced cancellation, a 102797-byte certificate and 16 peer
certificates. This record parsing seam requires review when updating the provider.

TLS exposed three existing compiler ownership defects, fixed with failing-before probes:

- Generic borrowed payload/parameter consumption now classifies substituted types and rejects
  E2510 for owners. Canonical lowered where predicates distinguish unavailable eager method
  instances, preserving constrained Copyable methods and borrowed view returns.
- Implicit owned T-to-T? return promotion moves its source before scope cleanup, avoiding a
  premature release and second drop. Direct returns and borrowed view returns keep their rules.

The full gate also exposed alloc.io/alloc.encoding constructors that stored implicit read parameters as owners. BufReader and BufWriter now explicitly consume their inner transport, as required by the existing owning-wrapper contract. The two network adapter tests are the failing-before controls, and both corrected replays pass. At that intermediate snapshot, a fresh full gate was required for this correction; final TLS results appear below. Decoder/Encoder owner inputs were a separate known limitation at the TLS snapshot: their constructors rejected an owning reader with E2510, and consuming parameters exposed view-lifetime limitations. Those earlier codec constructor changes and exploratory compiler edits were reverted. The deterministic IO-CODEC-OWNING-INPUT probe recorded that limitation. The subsequent owning-input correction passes GC/no-GC acceptance; the [codec delivery record](io-codec-owning-input.md) records the final checks and provider-build limitations.

The existing generic pin fixture now explicitly declares `move r: T`, so its intended second
use still checks E0801; a read parameter cannot validly be consumed by pin in the first place.

## Encapsulation correction

A final adversarial source check found two safe extraction routes: mutable borrowing of the protected inner field and experimental partial field moves. The existing Phase40 field-write prohibition now applies before mutable calls, aliases, iteration and projected stores. TlsStream declares an empty protected Drop; automatic field glue retains cleanup ownership, and existing Phase28 section13.6 rejects partial extraction. Four independent controls were accepted by the earlier frozen compiler and now reject E4009; direct partial extraction rejects E2509. Reads and trusted/defining-module writes remain valid. No normative rule or diagnostic changed. Final GC/no-GC and matching-source Linux acceptance pass after this correction.

Read provenance is now retained through `try … else`, named aliases, projections, blocks,
conditional/match results, aggregate composition and slice tails. A borrowed owning payload
cannot acquire write permission by binding it, and `Array.slice()` retains the read receiver's
element permission. Both new ledger probes were accepted by `tn-sealed.exe` and reject E1001
with the final compiler. Copyable values keep independent mutable state, including iterator
cursors; the actual elements remain borrowed. Constructed aggregates qualify only their read
components, so an independent scalar or cursor stays mutable. Assignment joins retain possible
read origins without duplicating paths. A borrowed optional payload keeps the original owner's
loan until its last use, including indexed sources; moving that owner is E1103. Copied scalar
payloads remain independent. All five permission/loan probes have accepted-before and
rejected-after controls. Canonical binding-access metadata reaches HIR,
and method lowering resets its local read/pattern state between bodies. Positive and negative
fixtures cover these distinctions. Existing writable network/stdin/TLS buffers now call
`slice_mut()`; assertions and expected outputs are preserved. `core.io` uses safe `tail`/range
subviews instead of reconstructing writable storage from a helper's read parameter.

## Final validation

The frozen Windows compiler is `target/tls-implementation/tn-reviewed-final.exe`, SHA256
`2300114f97a90b071d8229d28f1d852a71ae43aec63c10c3ecd1a4bfd54efcd3`.
The final manifest covers6563 compiler/test/provider inputs and has SHA256
`2fc2d5f05d0860fe9f1390865b4836893e330912fea44c9a16fa8463de77ff46`.
Post-run comparison reports zero changed/added/deleted inputs. Provider validation checks all
2564 retained upstream files; Git includes every manifest entry without text conversion.

| Gate | Actual result |
| --- | --- |
| Windows full nextest, 8 runner threads and `TN_TEST_JOBS=8` | `2694 tests run: 2694 passed (13 slow), 1 skipped`, 937.528s, exit0 |
| Language corpus, frozen compiler | `2385 passed, 0 failed`, exit0 |
| Focused access suite | `135 passed, 0 failed`; positive scalar/cursor/component fixture has matching output in GC and no-GC |
| Windows public TLS | 21/21 within the full gate, including ten GC/no-GC runtime pairs and17 source programs checked in both modes |
| Linux public TLS | 21/21, zero failed/ignored, 436.40s; matching frozen/current source manifests |
| Native TLS, Windows and Linux | strict constructors132, engine9 modes and metrics2 tests pass; wrong-time, allocation/RNG mapping and leak negative controls retained |
| Ledger | `OPEN=7 DRIFT=0 REGRESSION=0 ok=234`, exit0 |
| Consolidated audit | `phases=61 gaps=762 alta=159 diag_rows=81 status_blocks=0 rc_mapped=194`, exit0 |
| Workspace build (including frozen C), check, all-features clippy, doctests, fmt | all exit0 |
| Final read/loan static review | no concrete findings; scope and dynamic evidence recorded separately |

The one skipped Rust test is the existing manually invoked completion-latency benchmark.
The frozen-C differential remains opt-in under ENG-5.3; no new C-backend functionality is claimed.
Linux command lines, binary hashes and native-input equality are in the
[matching-source Linux record](net-tls-linux-final.md). Windows logs use the
`*-reviewed-final.log/.exit` names under `target/tls-implementation`.

At the 2026-11-30 TLS acceptance snapshot, the seventh open ledger item, WRITE-TUPLE-FIELD-ARG,
was reproduced on both `tn-sealed.exe` and the compiler tested then: a write argument to a tuple
field updated a copy, printing2 instead of3. It was subsequently fixed in `9f2f4e47`; see the
[tuple delivery record](tuple-write-field-arg.md). The independent scalar component regression
fixture used direct field assignment and also checked a cursor receiver. IO-CODEC-OWNING-INPUT
was also open at that TLS snapshot; its subsequent correction passes GC/no-GC acceptance as of
2026-12-02; see the [codec delivery record](io-codec-owning-input.md) for exact checks and full-gate limitations.
Neither observation was a regression of a closed probe or a failure of the delivered TLS matrix.

Intermediate snapshots were not accepted: the continuation's first full run had2649/2694,
the sandboxed provider run had2669/2694, and the pre-final-loan run had2690/2694. Causes and
controls remain in their logs: overly strict cursor inference; callers needing `slice_mut()`;
native Perl/jom setup and sandbox child execution; and new loan/positive fixtures arriving
after older test binaries were built. The vectorizer's invalid read-source reassignment now
uses a writable source while retaining its optimization-rejection assertion; an E1001 fixture
pins the invalid original. A Windows executable lock was avoided with a frozen compiler and
isolated build. Disk exhaustion interrupted one ledger/audit attempt and Linux linking;
only generated Rust incremental caches were removed, then affected commands were repeated.
Sources, binaries and retained evidence were preserved. The final clean full run above
includes all corrections and final fixture contents.

The optional staged whitespace check reports one final blank line in each of three frozen
native inputs (`tls_bridge.h`, `net_udp_suite.c`, `tls_engine_suite.c`). They are retained
to preserve the exact validated native source bytes. A check permitting final blank lines
has no other whitespace errors; upstream vendor bytes are checked separately by SHA256.

## Lowering performance acceptance (ENG-5.2)

All ten versioned `tools/benchmarks/ecs_memory/ecs-tn` workloads ran with `-O2 --backend llvm`
in both GC modes against frozen `tn-sealed.exe` and the final compiler. The comparison uses
the existing harness preparation/parser and stock runtimes, two warmups and five randomized
paired samples per case. Builds, full tests and Linux replays completed before timing.
Every semantic output matches. Ratios below are after/before median work time.

| Workload | GC | No-GC |
| --- | ---: | ---: |
| churn | 1.0310 | 0.9690 |
| insert | 1.0544 | 0.9851 |
| mutate_copy | 1.0048 | 1.0041 |
| mutate_place | 0.9800 | 1.0430 |
| plan | 1.0239 | 0.9919 |
| query_position | 1.0472 | 1.0721 |
| query_pv | 0.9768 | 1.0070 |
| query_pvp | 1.0055 | 0.9252 |
| transform_copy | 0.9986 | 1.0638 |
| transform_place | 0.8910 | 0.8975 |

The short measurements range0.8910..1.0721. These are not claimed as speedups or unexplained
runtime regressions: all20 LLVM modules have identical instructions, calls, layouts and
optimization metadata after `opt --strip-debug` and consistent renaming of identified type
names by declaration order. The differences were debug source directories and unstable type
instance names. This establishes no added runtime work in this suite; millisecond timing
variation is retained rather than hidden. Raw samples, compiler hashes and the exact IR
comparison are in `target/tls-implementation/benchmark-read/{results,inventory,nondebug-ir-comparison}.json`;
the retained runner is `benchmark_read_compare.py` and its final build/run logs are adjacent.

## Measured native work

The native metrics harness uses supported OpenSSL allocation hooks plus tracked native
allocations, including simultaneous client/server objects and provider caches. Warm normal,
large-certificate and RSA4096/16-peer-certificate repetitions return to stable provider live
baselines and **zero native live bytes**. Failure paths also balance. A deliberate leak control
fails its zero-live assertion. Both portable Windows/Linux harness replays pass.

The final Windows full-gate sample reports peak **1,742,721 requested bytes**, maximum observed
native export step **98.3177ms**, and maximum checkpoint-observed cancellation-to-return
**0.1003ms**. Numbers exclude allocation headers, allocator overhead, stack/static/OS memory
and RSS. Large certificate and maximum peer count are separate samples. They are measurements,
not simultaneous limit saturation or a hard realtime SLA: one step can verify an entire
bounded certificate chain. An arbitrary asynchronous signal-to-return bound is not claimed.
Final raw Windows data and generated controls are in `target/tls-implementation/metrics-reviewed-final/`; the earlier portable source/archive record remains in `metrics-README.md`.

## ENG-6.1 delivery record

```yaml
spec_ref: "net-tls-specification.md rev1 frozen; Phase51 rev48 Partial, section2.32"
files_changed:
  - path: crates/resolve/src/std_net_tls.tn
    why: "Checked immutable configurations/time and owned blocking TLS streams over Transport."
  - path: crates/resolve/src/stdlib.rs
    why: "Register and parse/layer-test std.net.tls."
  - path: crates/runtime-c/src/tls.c
    why: "Strict constructors, bounded authenticated input and per-context time verification."
  - path: crates/runtime-c/src/tls_stream.c
    why: "Synchronous provider pump and exact ownership/failure/shutdown state machine."
  - path: crates/runtime-c/src/tls_bridge.h
    why: "Private scalar ABI with synchronous borrowed buffers."
  - path: crates/link/src/tls_provider.rs
    why: "Validated offline provider discovery/build/cache."
  - path: crates/driver/src/pipeline.rs
    why: "Semantic lazy activation and executable fingerprint."
  - path: crates/hir/src/lower.rs
    why: "Carry canonical predicates/access metadata and reset method-local read state."
  - path: crates/ty/src/check/mod.rs
    why: "Preserve read provenance through aliasing expressions and mutable argument checks."
  - path: crates/ty/src/check/configure.rs
    why: "Initialize component-provenance metadata in the checker."
  - path: crates/ty/src/check/stmt.rs
    why: "Record canonical inferred read access and independent aggregate component paths."
  - path: crates/ty/src/check/expr.rs
    why: "Retain read origins across assignment joins and projected stores."
  - path: crates/analyses/src/mir_loop_dynamic.rs
    why: "Keep the header-reassignment vectorization rejection test valid with a writable source."
  - path: crates/mir/src/lower.rs
    why: "Enforce borrowed generic ownership, optional return promotion and try-view loans."
  - path: third_party/tls
    why: "Pinned unchanged provider sources, notices, profile and updater manifest."
  - path: crates/driver/tests/tls.rs
    why: "Public generic/loopback and GC/no-GC acceptance."
  - path: crates/runtime-c/tests
    why: "Strict constructor, engine, real fault and memory/work measurement harnesses."
invariants_preserved:
  - "Application time before chain selection, with no OS fallback or implicit roots."
  - "Opaque underlying E and exactly-once ownership; no socket extraction."
  - "Independent lazy TLS dependency; frozen C development policy."
spec_gaps_found: []
tests_added:
  - "Public21 and source34 TLS matrix; native constructors132 and engine9 modes."
  - "Native requested-memory, step and checkpoint-stop measurements, portable evidence paths."
  - "Three deterministic ownership probes, five read-provenance/loan probes and compiler/trust fixtures."
commands_run:
  - cmd: "cargo build -p driver -p codegen-c"
    result: pass
    note: "Current compiler frozen as tn-reviewed-final.exe; isolated target/tls-read-build."
  - cmd: "python scripts/reverify_gaps.py --tn target/tls-implementation/tn-reviewed-final.exe"
    result: pass
    note: "OPEN7 DRIFT0 REGRESSION0 ok234; ledger-reviewed-final.log/.exit."
  - cmd: "target/tls-implementation/tn-reviewed-final.exe test tests"
    result: pass
    note: "2385/0; access-focused suite135/0 and five red/green provenance/loan controls verified."
  - cmd: "cargo check --workspace --all-targets; cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: pass
    note: "Both separate commands exit0."
  - cmd: "cargo test --workspace --doc; cargo fmt --all -- --check"
    result: pass
    note: "Both separate commands exit0."
  - cmd: "cargo nextest run --workspace --no-fail-fast --test-threads 8"
    result: pass
    note: "TN_TEST_JOBS=8; native_env.ps1; 2694/2694, one existing manual benchmark skipped, 937.528s."
  - cmd: "python target/tls-implementation/benchmark_read_compare.py build; python target/tls-implementation/benchmark_read_compare.py run"
    result: pass
    note: "10 workloads, both GC modes, five paired samples; outputs match and20 non-debug/type-alpha-normalized LLVM modules are identical."
metrics_exceeded:
  - rule_id: ENG-3.4
    value: "TLS pump exceeds the usual helper size"
    justification: "One cohesive native/Transport retry, budget and failure state machine."
  - rule_id: ENG-3.4
    value: "Read-provenance AST visitor exceeds80 lines"
    justification: "One field/element provenance traversal covers constructors, branches and projections; artificial dispatch helpers would obscure the transfer rules. Reviewed with concrete negative and independent-component positive fixtures."
open_risks:
  - "IO-CODEC-OWNING-INPUT: open at the TLS acceptance snapshot; buffered I/O adapters were corrected. Follow-up 2026-12-02: owning-input and GC/no-GC acceptance pass; full-gate provider-build timeouts and successful TLS replays are documented in io-codec-owning-input.md."
  - "WRITE-TUPLE-FIELD-ARG: open at the TLS acceptance snapshot (both tn-sealed.exe and the compiler tested then printed2 instead of3); subsequently fixed in 9f2f4e47. See tuple-write-field-arg.md; the original snapshot was not a closed-probe regression."
  - "Cancellation checkpoints bound work, not hard realtime latency of a crypto operation."
  - "Bundled provider updates must replay native contract and record-preflight tests."
```

Filesystem rev48 work is preserved and Phase51 remains Partial. This final acceptance
supersedes the earlier in-progress TLS snapshots retained in the ledger history.
