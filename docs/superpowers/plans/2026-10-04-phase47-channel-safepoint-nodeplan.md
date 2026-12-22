# Phase 47 slices 1+2 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps carry an explicit status label (`- [Done]`, `- [Partial]`, `- [In progress]`, `- [Blocked]`, `- [Deferred]`, `- [Not started]`) instead of a checkbox, and each task carries a `**Status:**` line.

**Goal:** Land the Phase 47 runtime-only primitives (bounded-channel stress evidence + `parallel for` chunk start/end safepoints) and record the node-plan dispatch decision that gates Barrier/Channel/H.

**Architecture:** Two runtime tasks with no surface exposure (C-level stress tests only, serial `.tn` behavior byte-identical), plus one read-only decision spike whose output is a frozen-doc record (rev 57, status stays Partial).

**Tech Stack:** Stable Rust; `clang` on PATH (runtime-c tests skip otherwise); `cargo test -p runtime-c`; `cargo run -q -p driver -- test tests`.

**Spec:** `docs/plans/phase-47-async-parallel.md` §§13 (rows B/F/G/H), 14 (items 1–4, 6, 8, 9), 24, 26, 32, 35.1, 42, 46, 55, 56; `crates/runtime-c/src/lib.rs`; precedents `crates/runtime-c/tests/barrier.rs`, `crates/runtime-c/tests/parallel_for.rs`.

## Status

**Plan status: Done** — this plan's three slices landed and verified; the *phase-47 phase* remains `Partial` (its later increments), and its banner stays the phase-level source of truth. This board is the task-level view, re-derived from the tree.

**Labels:** `Done` · `Partial` · `In progress` · `Blocked` · `Deferred` · `Not started` — definitions and the re-derivation rule in [`README.md`](README.md).

| Task | Status | Evidence | Remainder |
|---|---|---|---|
| Task 1 — bounded-channel stress | **Done** | `crates/runtime-c/tests/channel.rs` (`the_channel_preserves_every_element_across_blocking_peers`, `blocking_peers_survive_a_forced_collection`); `cargo test -p runtime-c` 11/11 | — |
| Task 2 — `parallel for` chunk safepoints | **Done** | `tn_gc_safepoint()` in `lib.rs`: `tn_parallel_chunk_run` (551/553), `tn_parallel_run_range` (564/566) | — |
| Task 3 — node-plan dispatch decision | **Done** | `docs/plans/CHANGELOG.md` rev 57 entry; banner `Revision: 57`; §13 row B / §14 item 1 | the follow-on slice it names |

## Global Constraints

- Windows host (`x86_64-pc-windows-msvc`); runtime-c tests skip when `clang` is not on PATH (keep the skip).
- One workspace test run at a time (shared `target/`; runtime-c drivers write `target/runtime_c_tests/`).
- Do NOT commit; leave all work uncommitted (repo rule, `AGENTS.md`). Each task ends with verification + diff review, no `git commit`.
- Frozen-doc edits: `docs/plans/CHANGELOG.md` entry FIRST, then banner `Revision:` bump, then banner + `docs/plans/README.md` + `docs/IMPLEMENTATION_PLAN.md` prose sync; `python scripts/check_status.py --self-test` and `python scripts/check_status.py` must both succeed. No normative rule changes: design §§9/46 schedule semantics untouched.
- No surface exposure: no `.tn` fixtures, no library wrapper, no new diagnostic codes, no parser/HIR/MIR/codegen changes.
- Never invent behavior the spec leaves open; if a probe finds a defect outside the slice, record it with owner/trigger and stop.

## Review Focus

- A send on a full ring blocks until a receiver drains (no lost wakeup, no spin-forever) — pinned by Task 1, test `the_channel_preserves_every_element_across_blocking_peers` (capacity 4, 2000 in-flight items).
- A receive on an empty ring blocks until a send arrives — pinned by Task 1, same test (receivers spawn before senders).
- `tn_channel_init(ch, 0)` clamps to capacity 1 and still round-trips — pinned by Task 1, driver prologue step.
- Blocked peers stay admissible to the stop-the-world rendezvous (forced collection loses nothing, deadlocks nothing) — pinned by Task 1, test `blocking_peers_survive_a_forced_collection` (`TN_GC_THRESHOLD=1`, byte-identical report).
- Chunk start/end safepoints change no observable behavior — pinned by Task 2, gates `cargo test -p runtime-c` 11/11 + full `.tn` suite 935/935.

---

## File Structure

- Modify (review-first): `crates/runtime-c/src/lib.rs:787-865` (`tn_channel_*`; fix only if Task 1 proves a defect).
- Modify: `crates/runtime-c/src/lib.rs:540-562` (`tn_parallel_chunk_run`, `tn_parallel_run_range`; chunk bracketing safepoints).
- Create: `crates/runtime-c/tests/channel.rs` (cargo auto-discovers `tests/*.rs`; no `Cargo.toml` change).
- Modify (Task 3, in order): `docs/plans/CHANGELOG.md`, `docs/plans/phase-47-async-parallel.md` (banner + §13 row B + §14 item 1), `docs/plans/README.md` (phase-47 row), `docs/IMPLEMENTATION_PLAN.md` (phase-47 row).

Tasks 1 and 2 touch the same file (`lib.rs`) in disjoint regions — run them sequentially. Task 3 is read-only until its doc edit and is independent of 1–2.

---

### Task 1: Bounded-channel stress evidence
**Status: Done** — the channel stress tests landed; `cargo test -p runtime-c` 11/11.

**Files:**
- Create: `crates/runtime-c/tests/channel.rs`
- Modify (only on proven defect): `crates/runtime-c/src/lib.rs:787-865`
- Reference (do not modify): `crates/runtime-c/tests/barrier.rs` (harness pattern), `crates/runtime-c/tests/parallel_for.rs:33-95` (`compile_and_run` with env)

**Interfaces:**
- Consumes: `runtime_c::GC_RUNTIME` (`crates/runtime-c/src/lib.rs:30`); `void tn_channel_init(void* ch, int64_t capacity)`; `void tn_channel_send(void* ch, void* slots, int64_t elem_size, const void* value)`; `void tn_channel_receive(void* ch, void* slots, int64_t elem_size, void* out)`; `void tn_gc_init(void*)`; `static void tn_gc_safepoint(void)` (spin admissibility, already inside send/recv).
- Control-block contract under test (from the in-tree comment): byte 0 = 4-byte `int` lock word; bytes 8/16/24 = `int64_t head/tail/capacity` via `tn_channel_fields`; `head`/`tail` monotonic, slot = `index % capacity`, occupancy = `tail - head`. The test exercises this only through the four public symbols, never by poking the layout.
- Produces: `the_channel_preserves_every_element_across_blocking_peers`, `blocking_peers_survive_a_forced_collection` as the F-row runtime-half gates.

- [Done] **Step 1: Write `crates/runtime-c/tests/channel.rs`**

  Copy the `clang_available`, `repo_root`, `compile_and_run` (with `env` param), `BACKEND`-style OS-thread shim, and `RUN_TIMEOUT = 30s` shape from `barrier.rs`/`parallel_for.rs`. The C driver:
  - Prologue (main thread, no threads): `tn_channel_init(&ch, 0)` must clamp; send one `int64_t`, receive it back, assert equality (covers Review Focus line 3).
  - Threaded phase: `tn_channel_init(&ch, 4)`; `int64_t slots[4]`; spawn 2 receivers FIRST (covers empty-block), then 2 senders; sender `s` sends 500 values `s * 100000 + i`; receivers `tn_channel_receive` 1000 times total into atomic totals + atomic count; join; print exactly:
    ```
    total=50249500
    count=2000
    ```
    (`0+…+499 = 124750`; sender1 adds `500*100000`; total `124750 + 50124750 = 50249500`.)
  - Test 1 asserts stdout equals `"total=50249500\ncount=2000\n"`.
  - Test 2 runs the same driver with env `[("TN_GC_THRESHOLD", "1")]` and asserts the byte-identical report (covers Review Focus line 4).
  - Both tests start with the `clang_available` skip exactly as `barrier.rs:165-169`.

- [Done] **Step 2: Run the new tests**

  Run: `cargo test -p runtime-c --test channel`
  Expected: `2 passed`. If either fails, root-cause per `systematic-debugging` (first suspect: the uncommitted `lib.rs:787-865` hunk) and make the smallest correction inside `lib.rs:787-865` only; re-run. If the defect is outside that range, stop and report (do not redesign).

- [Done] **Step 3: Run the full runtime-c gate + fmt**

  Run: `cargo test -p runtime-c`
  Expected: `11 passed` (9 existing + 2 new), `0 failed`.
  Run: `cargo fmt --all -- --check`
  Expected: exit 0 (run `cargo fmt --all` first if the new file is unformatted, then re-check).

- [Done] **Step 4: Diff review, leave uncommitted**

  Run: `git status --short`, `git diff --stat`. Expected: only `crates/runtime-c/tests/channel.rs` new (+ `lib.rs` only if Step 2 forced a fix). Report the diff; do not commit.

---

### Task 2: `parallel for` chunk start/end safepoints
**Status: Done** — both chunk runners are bracketed; no observable behavior change.

**Files:**
- Modify: `crates/runtime-c/src/lib.rs:540-562`

**Interfaces:**
- Consumes: `static void tn_gc_safepoint(void)` (`lib.rs:163`; no-op unless a collection is in progress — hence no observable effect).
- Design authority: §35.1 mandatory list includes "`parallel for` chunk start/end" (`phase-47:43`); "safepoint locations never include ordinary loop backedges" (`phase-47:191`) — so bracket chunks, never the per-iteration loop.
- Produces: chunk-boundary safepoint coverage for increment H with zero behavior delta.

- [Done] **Step 1: Bracket both chunk runners with `tn_gc_safepoint()`**

  In `tn_parallel_chunk_run` (`lib.rs:540-555`): one `tn_gc_safepoint();` after the slot save/set (`tn_parallel_worker = chunk->slot;`) and one before the slot restore (`tn_parallel_worker = saved;`).
  In `tn_parallel_run_range` (`lib.rs:557-562`): one `tn_gc_safepoint();` after `saved` is set and one before it is restored. (This covers the caller's own slice and the uncovered tail, which also are chunks.)
  No other change: no signature, no comment-block rewrite beyond one line per site naming "§35.1 chunk start/end".

- [Done] **Step 2: Run the runtime-c gate**

  Run: `cargo test -p runtime-c`
  Expected: `11 passed` (post-Task-1 count), `0 failed` — including `a_forced_collection_changes_nothing_observable`.

- [Done] **Step 3: Run the full language suite + lints**

  Run: `cargo run -q -p driver -- test tests`
  Expected: `935 passed, 0 failed` (the pre-existing `expect-stdout` warnings on `handle_storage_traced`/`explain_memory`/`fallback_explained`/`interface_value_traced`/`trusted_report` are harness noise, not failures).
  Run: `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings`
  Expected: both exit 0.

- [Done] **Step 4: Diff review, leave uncommitted**

  `git diff --stat` shows only `crates/runtime-c/src/lib.rs` (+ Task 1's files if still uncommitted). Report; do not commit.

---

### Task 3: Node-plan dispatch decision spike + record
**Status: Done** — the dispatch decision is recorded (phase-47 rev 57); the follow-on implementation slice it names is outside this plan.

**Files:**
- Read-only: `crates/analyses/src/mir_parallel.rs:375-437` (`parallel_regions`), `crates/mir/src/lower.rs:1414-1454` (region lowering), `crates/codegen-c/src/body.rs:542-564`, `crates/codegen-llvm/src/body.rs:495-506` (serial emission points), `crates/codegen-c/src/body.rs:1991` + `crates/codegen-llvm/src/body.rs:3145` + `crates/hir/src/data.rs:830` (`tn_parallel_for` closure-pair precedent), `crates/codegen-c/Cargo.toml` + `crates/codegen-llvm/Cargo.toml` (does codegen depend on `analyses`?).
- Modify (in this order): `docs/plans/CHANGELOG.md`, `docs/plans/phase-47-async-parallel.md`, `docs/plans/README.md`, `docs/IMPLEMENTATION_PLAN.md`.

**Interfaces:**
- Consumes: §14 item 1's two recorded ways out — (i) checker-side independence (duplicates the frozen edge rule, disfavored), (ii) codegen-side emission where the DAG is available.
- Key probe facts to establish: `parallel_regions` needs `(&MirBody, &FnLive, &EffectMap)` — record whether codegen can obtain `FnLive`+`EffectMap` today; the `tn_parallel_for` precedent already outlines one body as a closure pair by address (rev 48) — record reuse vs new machinery; the rev-48 ~10-site match-arm cost for a state machine.
- Produces: a recorded decision (option A outline-private-functions / B per-region state machine / C codegen-emitted dispatch) with owner/trigger for the follow-on implementation slice.

- [Done] **Step 1: Probe the three options (no code changes)**

  (a) Outline: trace what a node's captures would be (`NodeEffects` + reads/writes region sets, `mir_parallel.rs:49-80`) and where drop flags/storage markers would have to cross the outline boundary; cite the `tn_parallel_for` closure-pair shape as the closest existing machinery.
  (b) State machine: list every `match` site over `mir::Stmt` that would grow a dispatch arm (rev 48 estimates ~10: liveness, ownership, drops, init, both backends, …) by grepping `ParallelNode` across `crates/`.
  (c) Codegen emission: answer from the read-only list whether `codegen-*` can call `analyses::mir_parallel::parallel_regions` (crate dep + `FnLive`/`EffectMap` availability at codegen time).
  Write the trade-offs down (3–6 lines each) and pick one; if none is viable without duplicating the frozen edge rule or breaking drop/marker soundness, say so — "no decision, here is the missing piece" is a valid spike output.

- [Done] **Step 2: Record the decision (CHANGELOG first)**

  Append a `phase-47 rev 56 → 57` entry to `docs/plans/CHANGELOG.md` FIRST, then: banner `**Revision:** 56` → `57` with the decision in one sentence; §13 row B status cell: append the chosen option + owner/trigger of the follow-on slice; §14 item 1: replace the open materialization question with the decision and its consequences for items 2–4. Status classification stays `Partial` — change no status word.
  Sync prose in `docs/plans/README.md` (phase-47 row) and `docs/IMPLEMENTATION_PLAN.md` (phase-47 row): append the rev-57 decision clause only.

- [Done] **Step 3: Verify status agreement + rule stability**

  Run: `python scripts/check_status.py --self-test` then `python scripts/check_status.py`
  Expected: `all parser checks passed` / `all banners, index, and roadmap rows agree`.
  Run: `rg -n "canonical (serial|deterministic) schedule|legal sequential" docs/plans/phase-47-async-parallel.md`
  Expected: §§9/46 semantics sentences byte-unchanged (decision text only added).

- [Done] **Step 4: Diff review, leave uncommitted**

  `git diff --stat` shows the four doc files only. Report; do not commit.

---

## Self-Review

1. **Spec coverage:** §26 bounded-channel algorithm → Task 1 (symbols + stress); §35.1 chunk safepoints → Task 2; §14 item 1 decision → Task 3; items 2–4 explicitly deferred to the follow-on the decision names (recorded, not started). §32 happens-before is exercised by Task 1's totals (lock release/acquire pairing) without a new assertion mechanism — adequate for a runtime primitive at this stage.
2. **Step scan:** every step names its file, exact symbol/test/command, and expected output. Task 2 has no new test file by design (observable-no-change slice; existing gates are the test). Task 3's "test" is `check_status.py` + the semantics grep — the only executable gates a doc record admits.
3. **Type consistency:** test names match across steps; `tn_channel_*` signatures copied from `lib.rs:819-848`; suite counts chain correctly (9 existing runtime-c → 11 after Task 1; 935 `.tn` baseline from the 2026-10-04 green run).
4. **Review Focus:** all five lines pinned to an owning task's test/gate above.
5. **Proportion:** plan is shorter than the phase-47 spec it argues from; bodies appear only where signatures + tests underdetermine the work (C driver shape, safepoint placement, probe list).
