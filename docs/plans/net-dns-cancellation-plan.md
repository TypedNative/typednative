# Explicit cancellable DNS implementation plan

> Execute continuously using the planning/TDD/parallel-agent workflows. Owner approved the written design and implementation/validation/commit2026-12-04; no further design/plan permission gate. Reuse the current checkout and immutable acceptance copies; preserve unrelated Unix-permission and status edits.

**Goal:** Add real cancellable resolve_dns* via c-ares while leaving system resolve* unchanged.
**Architecture:** One private channel per new active query, serviced by the existing four-worker/sixteen-queue DNS admission owner. Native stop notices end the channel independently of the DNS server. The compiler links a pinned offline provider only when the new API is used.
**Tech stack:** Existing Rust workspace, LLVM runtime C fragments, pinned c-ares, Windows native compiler and Linux WSL/zig validation.
**Spec:** docs/design/net-dns-cancellation-design.md rev1 approved DNS-C1; Phase51 rev62 section2.47. Existing phase rules and ENG-* apply.

## Fixed integration seams

- Native blocking entry `tn_net_resolve_dns(name_ptr,len,port,timeout_ms,token): i64`, same ABI/error/result-handle format as tn_net_resolve.
- Native async entry `tn_net_async_resolve_dns_task(name_ptr,len,port,deadline_ns,token): usize`, same Task leaf ABI as system DNS. Existing len/addr/close helpers handle both result kinds.
- New runtime constant NET_DNS_CARES_RUNTIME and codegen `net_dns_cares_fragment_source()`: the existing self-contained net fragment plus TN_DNS_CARES_RUNTIME=1 and native net_dns_cares.c. No c-ares headers/library on legacy net builds.
- c-ares provider link fragment name `net_dns_cares` replaces (never duplicates) the `net` fragment when activated. Preserve existing net platform libs and add provider compile/link args. Cache fingerprints include provider/config/source/toolchain and selected fragment. Ordinary imports/stdlib loading alone must not trigger c-ares preparation.
- Shared pool job owns native copied inputs, optional cancellation notice and normalized24-byte endpoint results. Legacy addrinfo lifecycle/oracles remain unchanged. Pool transitions and abandonment remain under its existing lock. The c-ares worker alone operates/cancels/destroys its private channel.
- Native validation: approved ASCII labels/length/trailing dot and numeric unscoped literals; no IDNA, hosts/NSS, search suffixes or sorting probes. All six methods use existing authority and cold-task/token borrowing categories.

## Review focus

1. A cancellation that only discards delivery must fail the real-wire test: prove channel teardown and worker reuse before releasing stalled DNS.
2. Completion versus cancellation must not publish freed storage, close another query's socket or double-free a result.
3. Imports and Task construction must not activate providers or native resources; missing provider cannot silently use system resolution.
4. Authority denial and route-probe sorting must not create unauthorized application connections.
5. Legacy system resolution retains all existing tests, four-worker/sixteen-queue cap and active abandonment.

## Tasks

### 1. Adoption and baseline
- [x] Record CHANGELOG before product edits; adopt Phase51rev62, preserve61 filesystem rules, synchronize status and check_status self-test/check.
- [x] Keep immutable a1ee4448 baseline, built driver/frozen C, ledger OPEN5/DRIFT0/REGRESSION0/ok249 and audit0 recorded in AGENTS.

### 2. Pinned dependency and lazy linking (parallel sidecar)
- [x] Verify official release/checksums/license, vendor source/config and implement offline build/cache in crates/link with dedicated tests, including negative controls for missing/mutated dependencies and no-activation on legacy networking.
- [x] Integrate the new fragment, provider flags and program-cache fingerprint without default C differential.

### 3. Native query cancellation (main)
- [x] Add a failing native ABI/real local DNS fixture before implementing query lifecycle.
- [x] Add native stop notices/normalized endpoint storage and common legacy/explicit admission; legacy semantics unchanged.
- [x] Implement c-ares DNS-only channel loop with cancel/deadline/Drop quiescence, captured errors and exactly-once cleanup. No managed references or per-query event thread.
- [x] Test blocked-server active cancel, reclaimed4 slots, no retransmits, sibling isolation, A/AAAA/TCP/truncation/errors, allocation/init failure and queue/callback races; negative control removes cancellation/teardown and fails.

### 4. Public API and ownership (parallel sidecar)
- [x] First observe missing resolve_dns API in a baseline check. Add six authority-checked methods in existing std_net_dns.tn/std_net_dns_async.tn, preserving old declarations and conversion ownership.
- [x] Add directive/public driver tests for cold calls, validation, token/deadline precedence, authority, GC roots/no-GC balance and errors. Update manual/09-stdlib.md with DNS/system distinction.

### 5. Immutable acceptance and delivery
- [x] Overlay exact own paths onto then-current committed baseline, excluding shared-file foreign hunks; freeze/hash compiler and source manifests.
- [x] Run Windows/Linux native/public O0/O2 GC/no-GC plus untouched legacy DNS/net/async/TLS controls. All temp/scratch/build caches remain inside checkout on Windows; use tn-linux with ext4 Linux scratch.
- [x] Full applicable workspace build/check/clippy/fmt/nextest/doctests, relevant corpus, status self-test/check; original TLS clocks/deadlines unchanged. If codegen source changes, run applicable ECS LLVM/timing comparison.
- [x] Reexecute ledger/audit after product changes; record EVERY run in AGENTS. Independent final review; resolve material findings and reverify affected gates.
- [x] Final report ENG6, reconcile adopted status/docs, verify exact staged blobs against tested source, requested scoped commit; no push.

## Rulings / execution ledger

- Approval selects DNS-C1; no replacement of default resolver or additional approval for already-authorized implementation/validation/commit.
- Main owns native admission/channel implementation and specs/status. Sidecars own disjoint provider/linking and public API/test files. Integrate by source manifests, never stage parallel filesystem work.
