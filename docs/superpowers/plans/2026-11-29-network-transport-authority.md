# Network Transport and Authority Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement task-by-task. No commits unless explicitly requested.

**Goal:** Deliver blocking Transport and monotonically restricted network capabilities before TLS.
**Architecture:** Preserve the existing TypedNative wrappers and direct native sockets. Add a nominal generic protocol, then immutable native refcounted policy snapshots checked by the wrapper before native operations; UDP retains its send policy.
**Tech Stack:** TypedNative embedded stdlib, Rust driver integration tests, C runtime fragments, Windows/Linux LLVM.
**Spec:** `docs/design/net-transport-authority-design.md`; Phase51 will promote the approved contracts before implementation. Owner's 2026-11-29 "prossia" approves continuing the proposed Transport/authority design. TLS scope is approved, but provider/time/crypto/API decisions still need investigation, not silent invention.

## Global constraints

- Reuse this checkout and preserve existing network/ownership edits; no new worktree or commit.
- Native root policy handle zero is unrestricted; safe code cannot mint or mutate one.
- Policies own all rules, retain immutable ancestors, and release iteratively exactly once.
- Every operation validates canonical numeric addresses before matching; mapped V6 normalizes for policy only.
- TCP remains blocking; C backend remains frozen. No compiler ownership/lowering changes.
- Existing network fragment/cache path embeds any new C policy text; non-network programs retain weak stand-ins.

## Review focus

- Every connect/listen/bind variant must reach a single checked path.
- UDP must retain rights beyond authority lifetime and cannot infer a send grant from receive.
- Wildcard/dual-stack checks apply independently to every ancestor; restricted port zero is denied.
- Root construction/test dispatcher and non-network programs must survive authority layout changes.
- No shutdown/close path duplicates ownership, including GC/no-GC and split.

### Task 1: Transport

Files: `crates/resolve/src/std_net.tn`, `crates/driver/tests/net_contracts.rs`, Phase51/status/index/roadmap/CHANGELOG.
- [x] Promote NTA-D1–D4 to Phase51 after CHANGELOG.
- [x] Write generic TCP protocol test and run before implementation to observe missing interface.
- [x] Add Transport<E>, explicit TcpStream conformance and budgeted flush/shutdown. Track TCP write-shutdown state for terminal-before-empty semantics without changing split handle ownership.
- [x] Verify inherited I/O, plain/timed/cancelled/empty/close, plus missing-slot/receiver/move failures and fake transport.

### Task 2: Authority

Files: `crates/resolve/src/std_net_authority.tn`, `std_net.tn`, `std_net_udp.tn`, `std_net_dns.tn`, `stdlib.rs`; `crates/runtime-c/src/net_policy.c`, `lib.rs`; `crates/driver/src/native_tests.rs`; integration/native tests.
- [x] Promote NTA-D5–D10 and concrete rule builders before implementation.
- [x] Write denial/monotonicity/UDP retention/mapped/wildcard/port tests; observe failure.
- [x] Implement immutable parent-linked native policy with atomic references, scalar ABI, rollback on allocation failure and owned rules; add weak non-network stand-ins.
- [x] Implement checked rule builders, restriction snapshot creation, clone/drop and root bootstrap; route all relevant public entry points through validation.
- [x] Verify success and denial for every operation/form, input mutation isolation, multiple generations, GC/no-GC, native resource counters/fault cases and Windows/Linux parity.

### Task 3: TLS readiness and delivery

- [x] Recheck primary provider documentation/support and inspect local dependencies; run bounded feasibility investigation before selecting/vendoring a provider.
- [x] Resolve TLS-Q1–Q4/Q6 explicitly or report exact remaining blockers; never claim a TLS implementation from the draft.
- [x] Run relevant tests and ENG-5 gates, language corpus, frozen-C build, ledger and audit; record AGENTS last run and structured delivery evidence.
- [x] Fresh whole-change review and fix consequential findings; synchronize status only to actual evidence.

## Execution rulings and evidence

- Security review required canonical/concrete destructor protection (Phase50 rev114) and full
  trust-conformance/associated-call enforcement (Phase40 rev15–17). Red cases preceded fixes;
  no MIR/default-order/ABI change. Four probes remain as closed regressions.
- Reuse of defaults across interfaces is conservatively checked for every protected candidate;
  a safe concrete override still works. Broader default ordering is not decided here.
- TLS was specified separately in Phase51 rev47 §2.32, preserving concurrent filesystem rev46
  §2.31. Application time was retained at the owner's explicit request; supported scoped clock
  configuration passed eleven native handshakes. Production TLS integration is not claimed.
- Full gate attempted2660:2656 passed/4 failed/1 skipped during concurrent filesystem edits.
  All four failures passed matching-current-source replays; no single clean full-current run.
  Latest networking17, Linux networking17/policy7, corpus2365 and ledger OPEN5/DRIFT0/REGRESSION0/ok224.
- Exact files, hashes, commands and remaining work: docs/status/net-transport-authority-delivery.md.
