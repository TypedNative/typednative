# Network contract reconciliation and next designs — 2026-11-29

This change applies the requested listener-documentation reconciliation and prepares concrete
Transport, authority and TLS designs for review in that order. It does not implement the new
interfaces or security policies. Existing uncommitted networking/ownership changes were preserved.

```yaml
spec_ref: "Phase 51 rev 44, frozen; Transport/authority/TLS companion designs rev 1, proposed"
files_changed:
  - path: docs/plans/CHANGELOG.md
    why: "Record normative listener-form narrowing before any implementation work."
  - path: docs/plans/phase-51-os-filesystem-process-library.md
    why: "Rev44 explicitly separates listener setup from deadline/token connect and accept."
  - path: docs/plans/README.md
    why: "Synchronize rev44 while retaining Partial classification."
  - path: docs/IMPLEMENTATION_PLAN.md
    why: "Synchronize rev44 roadmap and preserve historical gate evidence."
  - path: docs/status/phase-51.md
    why: "Record documentary correction without claiming new implementation."
  - path: docs/design/net-provider-design.md
    why: "Align listener description and point NET-D7/D13 review to companion designs."
  - path: docs/design/net-transport-authority-design.md
    why: "Propose Transport<E> and monotonic numeric-at-use authority restriction, including UDP."
  - path: docs/design/net-tls-design.md
    why: "Separate client/server TLS design with explicit certificates, trust, SNI, ALPN and readiness blockers."
  - path: docs/design/README.md
    why: "Index the proposals with explicit non-normative/non-implemented status."
  - path: docs/status/net-next-contracts-review.md
    why: "Record scope, evidence and pending decisions."
  - path: AGENTS.md
    why: "Record the mandatory ledger replay without attributing concurrent ownership work."
invariants_preserved:
  - "Phase51 remains Partial; no Transport, attenuation or TLS implementation claim."
  - "Only connect and incoming-connection accept wait have deadline/token variants in the existing TCP authority/listener surface."
  - "Existing TCP, UDP, split and resolver implementation remains untouched."
  - "Frozen C backend stays frozen; LLVM remains the development backend."
spec_gaps_found:
  - description: "§2.25 item3 promised nonexistent listen deadline/token variants."
    marker: "Phase51 rev44 §2.25 item3; CHANGELOG 2026-11-29"
    resolution_chosen: "Narrow the normative promise to connect; retain cancellable accept and synchronous listener setup."
  - description: "NET-D13's sketch lacks a TLS error domain and conflates graceful write shutdown with consuming resource release."
    marker: "NTA-D1–D4"
    resolution_chosen: "Propose generic error composition and budgeted shutdown distinct from immediate close; pending approval."
  - description: "Authority attenuation needs an operation matrix and UDP/bind rules in addition to numeric connect validation."
    marker: "NTA-D5–D10"
    resolution_chosen: "Propose monotonic owned restrictions and numeric checks at all relevant entry points; pending approval."
  - description: "TLS lacks a selected provider/configuration and accepted authentication/API/time/error contract."
    marker: "TLS-Q1–Q4/Q6"
    resolution_chosen: "Document separate draft and explicit closure criteria; do not invent or implement frozen TLS semantics."
tests_added: []
commands_run:
  - cmd: "cargo build -p driver -p codegen-c"
    result: pass
    note: "Finished dev profile in 0.19s; incremental hard-link fallback warnings. No implementation edits in this change."
  - cmd: "python scripts/reverify_gaps.py --tn target/net-next-contracts/tn.exe"
    result: pass
    note: "OPEN=5 DRIFT=0 REGRESSION=0 ok=220; target/net-next-contracts/ledger.log and ledger.exit (0)."
  - cmd: "python scripts/audit_consolidate.py"
    result: pass
    note: "phases=61 gaps=762 alta=159 diag_rows=81 status_blocks=0 rc_mapped=194; audit.log and audit.exit (0)."
  - cmd: "python scripts/check_status.py --self-test"
    result: pass
    note: "self-test: all parser checks passed."
  - cmd: "python scripts/check_status.py"
    result: pass
    note: "1072 asserted, 74 check-only, 0 pending; all banners, index, and roadmap rows agree."
  - cmd: "Local Markdown link/fence checks and explicit rev44 synchronization assertions"
    result: pass
    note: "3 new files, 2 local links; all targets exist, fences balanced."
  - cmd: "git diff --check -- <the eight edited tracked documentation files>"
    result: pass
    note: "No whitespace errors after removing an extra trailing blank line in the shared CHANGELOG."
  - cmd: "Full workspace tests/check/clippy/fmt and language corpus"
    result: skipped
    note: "Documentation-only scope; no new implementation or current full-workspace gate claim."
metrics_exceeded: []
open_risks:
  - "Transport/authority/TLS proposals require design approval before normative promotion/implementation."
  - "TLS provider feasibility, concrete public API, entropy/time integration and failure precedence are unresolved."
  - "Caller-supplied TLS verification time is a proposal requiring review, not a new std.time API."
  - "Resolver cancellation remains caller cancellation; active getaddrinfo continues occupying one of four workers."
  - "Concurrent ownership/network code is outside this documentation change and may change independently."
```

Compiler snapshot: `cb9a83bfb562e22be3d6b7e7a9f86dbbf0dcb0a9674c5aadce1e8274770fbcc1`
(SHA256), observed HEAD `1ab2f667`. The closed move-parameter-rebind probe already present
in this checkout is not a fix made here. No commit or publication was requested or performed.

Independent read-only builder review found four material gaps and one follow-up state-ordering
contradiction. The drafts now preserve opaque `Transport(E)` failures and poison on them,
forbid application writes once TLS shutdown starts, define wildcard policy predicates before
intersection, bound peer handshake work, and check terminal state before no-work shortcuts.
This does not resolve the explicitly OPEN design/adoption decisions or certify implementation.
