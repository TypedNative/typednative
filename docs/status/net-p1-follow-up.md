# std.net: three P1 findings

2026-11-29. The requested initial delivery was committed locally as **`bb9ce929`**, including TCP, runtime event/deadline/cancellation
corrections and the bounded DNS/concurrent split design. No push. This subsequent follow-up changes fragment detection; it does not
implement DNS, UDP, split or the remaining setup/close findings.

Historical snapshot: this P1 delivery was subsequently committed as `408f90fc`. Its then-open initialization/setup/close findings are
addressed by the [P2 follow-up](net-p2-follow-up.md). The evidence and risk list below describe the P1 snapshot.

1. **Read timeout after a Windows event wake:** corrected in `bb9ce929`. The bridge consumes events through `WSAEnumNetworkEvents`
   and rechecks deadline/token before another receive. The repeated-read regression passes on Windows and Linux.
2. **Cancellation while the socket is ready:** corrected in `bb9ce929`. Checks precede connect/accept/read/write and each send chunk;
   a write still returns the prefix already accepted. Ready-socket and partial-write regressions pass on both hosts.
3. **Whitespace changes network linking:** corrected in this follow-up. The driver recognizes adjacent lexer tokens `.` and identifier
   `net` in non-stdlib sources. Whitespace/newlines/comments are trivia; strings, template text and comments are not references.
   Code inside template interpolation is inspected. Fragment selection and frozen-C E9003 use the same predicate.

Before the correction, two new unit tests failed: `import std . net;` was missed, and a commented-out `import std.net;` was counted.
The native integration regression also failed: the spaced program printed `error` instead of `listening`. Logs:
`target/net-p1/red-unit.log` and `red-integration.log`, both exit 101.

After the correction, all **45 driver unit tests** and all **3 driver network integration tests** pass. The latter builds and runs four
equivalent programs (compact, spaced, block comment, line comment), then verifies E9003 for each on the frozen C backend. The
original TCP exchange and no-network program remain covered. No lexer grammar or Phase 51 normative rule changed.

Runtime replay (150 samples per series; milliseconds):

| Host | Accept, signaled p99 | Read, signaled p99 | Read, polled p99 |
|---|---:|---:|---:|
| Windows | 0.126 | 0.276 | 32.237 |
| Linux WSL2 | 0.115 | 0.074 | 20.103 |

The signaled limit is p99 < 2 ms; the polled test permits p99 < 40 ms to account for scheduling beyond a 20 ms wait slice. Both
suites report zero failures, including ready cancellation, repeated-read deadlines and Linux EINTR. The Linux replay uses the same
native C harness compiled in the prior follow-up: its bridge source still matches the current source after CRLF normalization.
This is a runtime replay, not a claim of running the newly changed compiler's integration suite on Linux.

```yaml
spec_ref: "Phase 51 rev 39, frozen, sections 2.24/2.25; Phase 01 rev 25 token/trivia contract"
files_changed:
  - path: crates/driver/src/pipeline.rs
    why: "Use the existing lexer for module/member detection instead of a substring scan."
  - path: crates/driver/tests/net.rs
    why: "Run equivalent spellings through native TCP linking and frozen-C refusal."
  - path: docs/design/net-provider-design.md
    why: "Close the whitespace-detection finding and document token behavior."
  - path: docs/status/net-validation-follow-up.md
    why: "Preserve historical results and link the subsequently resolved finding."
  - path: docs/status/net-p1-follow-up.md
    why: "Record commit provenance, P1 evidence and scope."
  - path: AGENTS.md
    why: "Record mandatory current-compiler gap re-verification."
invariants_preserved:
  - "Only non-stdlib program sources trigger the fragment; context module loading alone does not."
  - "A genuine .net member still triggers the fragment, even on an unrelated user type as the existing conservative rule allows."
  - "No new dependency, public API, error arm or backend feature."
  - "Existing byte counts, deadlines, cancellation and GC bracket remain unchanged in this follow-up."
spec_gaps_found: []
tests_added:
  - "net_fragment_detection_follows_tokens_instead_of_source_spelling"
  - "net_fragment_detection_ignores_literals_comments_and_longer_names"
  - "network_spelling_does_not_change_linking_or_the_frozen_backend_guard"
commands_run:
  - cmd: "cargo test -p driver --bin tn net_fragment_detection --offline -- --nocapture (before fix)"
    result: fail
    note: "Expected: 2 failing regressions, exit 101."
  - cmd: "cargo test -p driver --test net network_spelling --offline -- --nocapture (before fix)"
    result: fail
    note: "Expected: spaced program prints error; exit 101."
  - cmd: "cargo test -p driver --bin tn --offline"
    result: pass
    note: "45 passed, zero failed."
  - cmd: "cargo test -p driver --test net --offline -- --nocapture"
    result: pass
    note: "3 passed; four spellings each have native success and E9003 refusal."
  - cmd: "cargo test -p runtime-c --test net --offline -- --nocapture"
    result: pass
    note: "1 passed, zero C failures; current Windows p99 replay."
  - cmd: "WSL tn-linux: timeout 45 /root/work/net-follow-up/net_suite"
    result: pass
    note: "Existing matching C bridge/harness replay, zero failures; no new Linux compiler integration claim."
  - cmd: "cargo build -p driver -p codegen-c --offline"
    result: pass
    note: "Incremental-cache hard-link copy-fallback warnings, no build error."
  - cmd: "cargo check --workspace --all-targets --offline"
    result: pass
    note: "exit 0"
  - cmd: "cargo clippy --workspace --all-targets --all-features --offline -- -D warnings"
    result: pass
    note: "exit 0; incremental-cache copy-fallback warnings, no lint error."
  - cmd: "cargo fmt --all -- --check"
    result: pass
    note: "exit 0"
  - cmd: "python scripts/check_status.py --self-test; python scripts/check_status.py"
    result: pass
    note: "1071 asserted, 74 documented check-only, 0 pending; banners/index/roadmap agree."
  - cmd: "python scripts/reverify_gaps.py --tn target/net-p1/tn.exe"
    result: pass
    note: "OPEN=3, DRIFT=0, REGRESSION=0, ok=219; no new closed-gap claim."
  - cmd: "python scripts/audit_consolidate.py"
    result: pass
    note: "61 phases, 762 gaps, 159 high, 194 root-cause mappings."
metrics_exceeded: []
open_risks:
  - "Winsock initialization/setup failures and explicit close-error propagation remain separate findings."
  - "DNS, split and UDP remain unimplemented; no full-workspace test or full-corpus claim."
  - "The lexical detector reuses the existing lexer; no compiler-throughput improvement is claimed."
```

Current frozen compiler: `target/net-p1/tn.exe`, SHA256
`c1fa90cc7fc8a4683f4548f37ee99023ac5d45fa41e3b100c138c5ecbf9d3ae9`.

The initial delivery's commit is complete; this subsequent P1 correction remains uncommitted for review. No push was performed.
