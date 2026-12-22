# Crate review — `analyses`

Review of `crates/analyses/` (read-only). Every finding cites a line that was read.
Build/test/clippy were deliberately not run (parallel agents contend on the target
lock); no claim below depends on compiler output.

## 1. Scope and metrics

| File | Lines | Role |
|---|---:|---|
| `lib.rs` | 31 | Module list + crate-level doc map. No logic. |
| `cfg.rs` | 141 | Shared CFG helpers (`successors`, `predecessors`, `reachable`) and the load-bearing narrow shims (`narrow_rvalue_operands`). 2 unit tests. |
| `db.rs` | 158 | Demand-driven, revision-stamped cache for whole-program liveness and escape. 3 unit tests. |
| `queries.rs` | 864 | `call_graph` / `affected_bodies` (incremental invalidation), `closure_call_targets`, `closure_borrows_env`, `return_alias_params`. 15 unit tests. |
| `report.rs` | 109 | `--explain-memory` rendering + storage policy (E2001 / P1900). No tests. |
| `init.rs` | 641 | Phase 45 definite-initialization must-dataflow (`solve_body`) + E4505; also `stmt_accesses`, `apply_stmt`, `access_span` reused by `lifecycle`. No tests of its own. |
| `contracts.rs` | 422 | E4507 `requires`/`ensures` + E4508 program-exit obligation. No tests of its own. |
| `lifecycle.rs` | 230 | E4509 program-storage lifecycle states. No tests of its own. |
| `mir_init.rs` | 1266 | Thin orchestrator (`check` runs all three above) + 31 tests covering E4505/E4507/E4508/E4509. |
| `mir_ownership.rs` | 796 | Phase 9 whole-local + Phase 28 I1/I2/I7 + Phase 54 move-path ownership dataflow; E0801/E0803/E2507/E2508. 8 unit tests. |
| `mir_liveness.rs` | 509 | Phase 10 backward fixpoint, `last_use`, `def_point`, `loop_carried`, `live_in`/`live_out`. 3 unit tests incl. a path-enumeration cross-check. |
| `mir_access.rs` | 1791 | Phases 11–13 access regions, E1001/E1101/E1102/E1103, Phase 23 call-effect consumption (direct/closure/virtual/interface), Phase 45 E4506, Phase 25 handle alias groups, Phase 23 return-alias handle linking. 25 unit tests. |
| `mir_escape.rs` | 364 | Phase 14 escape kinds + interprocedural param-escape fixpoint. 8 unit tests. |
| `mir_storage.rs` | 311 | Phase 15/19/27 storage decisions (Stack+Local / Heap+Owned / Heap+Traced). 10 unit tests. |
| `mir_storage_boundary.rs` | 576 | Phase 15 §5.3 E1501 managed→local boundary (frame-slice witnesses). 9 unit tests. |
| `mir_drops.rs` | 926 | Phase 16 drop obligations, flag synthesis, `elaborate`, `verify` (E0903). 26 unit tests. |
| `mir_loops.rs` | 445 | Phase 34 loop recovery (dominators, natural loops, induction vars) + `vectorize_legal` + `gating`. 4 unit tests. |
| `mir_parallel.rs` | 943 | Phase 47 C.2b static DAG (`parallel_regions`, `static_width`, `access_labels`) and D.2 E4701 (`iteration_conflicts`). 8 unit tests. |
| `alias.rs` | 1061 | Phase 23 field-sensitive abstract locations, `FnEffects` summaries + whole-graph fixpoint, `ConflictResult`, Phase 45 storage effects, Phase 47 opaque/cancellation effects. 16 unit tests. |
| **Total** | **11,623** | 19 modules, 168 `#[test]` functions. |

### PROJECT_STRUCTURE.md accuracy

The Middle-table `analyses` cell (PROJECT_STRUCTURE.md:42) lists **16** modules,
not 17. Three exist and are unlisted: **`mir_storage_boundary.rs`** (E1501),
**`mir_loops.rs`** (Phase 34 loop analysis), and **`mir_parallel.rs`** (Phase 47
DAG + E4701). The prompt's "17 modules, omits `mir_storage_boundary.rs`" is one
short on both counts.

Other drift in the same file:

- The pipeline description (PROJECT_STRUCTURE.md:73–78) omits the effect-map
  build, the Phase 47 E4701 `parallel for` check, the E1501 boundary check, the
  `mir_drops::verify` gate, and the loop/DAG tooling stages, and it puts `escape`
  after `access` where the pipeline computes escape *before* access
  (`crates/driver/src/pipeline.rs:950–999`).
- "Liveness maps are keyed by `BodyKey`, never by body index" (line 88) holds for
  `mir_liveness`/`mir_access`/`mir_parallel` but **not** for `mir_escape`
  (`HashMap<usize, …>`), `mir_storage` (`StorageEntry::function: usize`),
  `mir_storage_boundary` (`(usize, LocalId)` keys) or `mir_loops::gating`
  (`(DefId, BlockId)`).
- `narrow_is_copy` is described as a `cfg` shim (line 89–93) but is a private
  function in `mir_ownership.rs:129`.

## 2. Responsibility and API surface

**Pass entry points the driver calls** (`crates/driver/src/pipeline.rs`):

| Call | Line |
|---|---|
| `mir_ownership::check_ownership` | 943 |
| `db.escape` + `alias::compute_effect_map` | 951, 954 |
| `mir_liveness::analyze` (direct, *not* via `Db`) | 961 |
| `mir_parallel::iteration_conflicts` (E4701) | 967 |
| `db.liveness_all` + `mir_access::check_access` | 987–996 |
| `mir_init::check` (init + contracts + program-exit + lifecycle) | 1004 |
| `db.escape` + `mir_storage::analyze` | 1015–1016 |
| `report::explain_storage` / `report::emit_storage_policy` | 1021 / 1025 |
| `mir_storage_boundary::check_boundary` | 1028 |
| `mir_drops::elaborate` (mutates MIR) | 1042 |
| `db.advance()` + `db.liveness_all` (re-query) | 1046–1047 |
| `mir_drops::verify` | 1048 |
| `mir_loops::analyze` / `vectorize_legal` | 1067 / 1071 |
| `mir_parallel::parallel_regions` / `access_labels` / `static_width` | 1104 / 1108 / 1131 |
| `mir_loops::gating` → `BackendInputs.loop_gating` | 1284 |

**`db::Db`** (db.rs:33–100). Two whole-program caches (`live`, `escape`), each
stamped with the revision it was computed at; `advance()` bumps the revision and
invalidation is lazy. Per-body liveness (`Db::liveness`) is a `BodyKey` lookup
over the one cached whole-program map, so the *first* per-body miss in a revision
fills it and later misses hit the cache. Documented determinism binding
(db.rs:17–24) is correct and consistent with layering rule 4.

**`queries`** (call-graph). `call_graph` resolves callees by mangled codegen
name; `affected_bodies` walks reverse edges and sorts by `(path, substs_fp)`
(queries.rs:85–89), so output is HashMap-order independent. Phase 23 precision
facts (`closure_call_targets`, `closure_borrows_env`, `return_alias_params`) live
in the same module and are all order-independent (`closure_call_targets`
sorts+dedups at queries.rs:162–163; `return_alias_params` is a monotone fixpoint
over ordered sets).

**`report`** (storage policy). `explain_storage` renders the design §39 format;
`emit_storage_policy` emits E2001 in `--strict-memory` and P1900 otherwise.
Correctly separated from `mir_storage`'s decision logic (report.rs:3–4).

**Shared CFG / walk usage.** Layering rule 2 is largely honoured: every pass
reaches the CFG through `cfg::successors`/`cfg::predecessors`/`cfg::reachable`,
and every rvalue-operand walk goes through `cfg::narrow_rvalue_operands`
(mir_liveness.rs:166, mir_ownership.rs:564, mir_access.rs:894, alias.rs:662).
Statement-level walks use `mir::walk::stmt_operands` directly
(mir_liveness.rs:176/183, mir_access.rs:860, mir_drops.rs:318). Two private CFG
duplications remain: `mir_ownership::predecessor_map` (mir_ownership.rs:197) and
`mir_loops::predecessors` (mir_loops.rs:214) rebuild what `cfg::predecessors`
answers, and `mir_loops::dominators` (mir_loops.rs:226) is a private dominator
implementation. `mir_storage_boundary` adds its own def/use/flow walkers
(mir_storage_boundary.rs:126–320).

**Canonical ownership per pass.** Ownership state → `mir_ownership`; liveness
and last-use → `mir_liveness`; access regions and the conflict matrix →
`mir_access`; escape kinds → `mir_escape`; storage decisions → `mir_storage`;
boundary rejection → `mir_storage_boundary`; drop obligations and flags →
`mir_drops`; effect summaries and field-sensitive overlap → `alias`; loop shape
→ `mir_loops`; the parallel DAG → `mir_parallel`; definite-init/contract/
lifecycle states → the shared solver in `init::solve_body`, with
`contracts`/`lifecycle` as read-only consumers of `FlowState`.

**Where passes overlap.**

- `mir_parallel::classify_node_pair` (mir_parallel.rs:284–309) re-implements the
  conflict decision with `alias::classify_conflict` but its own place test
  (`left.base != right.base || !alias::paths_overlap(...)`) instead of
  `mir_access::places_overlap`, so handle-group aliasing (Phase 25) is not
  consulted by the DAG. Deliberate, and bounded, but it is the second private
  overlap predicate.
- `mir_storage_boundary::frame_slice_root` and `mir_parallel::access_spans`
  both reconstruct "where is this binding live" from `def_point`/`last_use`.
- `alias::summarize_body` and `mir_access::check_call_effects` both translate
  callee effects through call arguments (`translate_callee_effects`,
  alias.rs:579; `CallerEffect` building, mir_access.rs:984–1075). The
  translation is correct in both; the *inputs* disagree (see Finding 4).
- `queries::call_graph` and `mir_escape`'s `def_to_index` (mir_escape.rs:40) both
  build call graphs from `Rvalue::Call`, on different keys (BodyKey vs DefId).

## 3. Architecture and design assessment

**Pass ordering and the post-`elaborate` re-query.** The ordering in
`pipeline.rs:940–1060` matches the documented pipeline and is coherent:
ownership → escape → effects → E4701 → liveness → access → init/contracts/
lifecycle → storage → boundary → `elaborate` → `advance` → liveness re-query →
`verify` → `mir::verify` → codegen. The stale-liveness hazard after
`elaborate` is closed correctly and transparently: the pre-mutation borrow is
scoped (pipeline.rs:1040–1043), `db.advance()` runs at 1046, and a re-query at
1047 forces recomputation. `elaborate` itself takes `&MirLiveness` but only uses
it as a "this body is known" filter (mir_drops.rs:284), so no stale liveness
reaches the drop logic. The one asymmetry: **escape is not re-queried after
`advance()`**, which is only safe because nothing after line 1046 reads it.

**`Db` cache invalidation on `advance()`.** Correct and minimal: entries carry
their own revision, `live_fresh`/`escape_fresh` compare against `self.revision`
(db.rs:58–64), and the unit test pins both the within-revision pointer identity
and the recompute-after-advance count (db.rs:115–131). The revision bump is
`wrapping_add` (db.rs:55), harmless.

**Fixpoint termination.** All seven fixpoints in the crate terminate:

- ownership: forward, join-only from bottom (`State::default` = all `Init`);
  `State::clear` kills a fixed path set, so the transfer is monotone
  (mir_ownership.rs:169–194).
- liveness: backward set union over a finite lattice
  (mir_liveness.rs:63–85).
- escape: whole-body recompute with wholesale replace but monotone growth of
  `param_escapes`; `local_escapes` is a monotone function of `param_escapes`
  (mir_escape.rs:51–163), and the inner closure/store propagation loop
  (mir_escape.rs:125–152) is guarded by an `added` flag.
- effect map: `union_with` only ever grows (alias.rs:295–333).
- return-alias: monotone over `BTreeSet`s (queries.rs:259–282).
- init/contracts/lifecycle: greatest fixpoint over finite `FlowState` sets,
  seeded at top for non-entry blocks (init.rs:179–209).
- loop dominators: monotone shrink from `all` (mir_loops.rs:235–258).

**`BodyKey` discipline.** `mir_liveness`, `mir_access` and `mir_parallel` are
all keyed by `BodyKey` — correct. `mir_escape` is keyed by body *position*
(`HashMap<usize, …>`, mir_escape.rs:31), and `mir_storage`
(`StorageEntry::function: usize`, mir_storage.rs:33, consumed at
mir_storage.rs:52–54) and `mir_storage_boundary` (`HashMap<(usize, LocalId),
_>`, mir_storage_boundary.rs:53, resolved by `std::ptr::eq` position search at
mir_storage_boundary.rs:88–94) inherit that index. `mir_loops::gating` and the
`--emit-loops` path key on `DefId` (mir_loops.rs:145, 149). See Findings 5 and 8.

**Narrow shims as spec-frozen behaviour.** Both shims are correctly preserved
and correctly documented. `cfg::narrow_rvalue_operands` (cfg.rs:49–68) hides
raw-pointer rvalue operands, and every pass that replaced the old per-pass
walker delegates to it; its two unit tests (cfg.rs:80, 132) pin the exact rvalue
set and the delegation fallback. `narrow_is_copy`
(mir_ownership.rs:129–138) keeps the pre-split `false` for
Vector/Matrix/Simd/Mask and delegates otherwise; its unit test
(mir_ownership.rs:778) even asserts the *wider* `ty::is_copy` answer it masks,
which is the right way to freeze a divergence. Neither is widened. The gap is
coverage, not fidelity: `narrow_rvalue_operands` is applied to rvalue walks
only, while statement-level walks use the full canonical `stmt_operands`
(Finding 13).

**Un-split "thin check" modules.** `mir_init.rs` is a genuine 42-line
orchestrator (mir_init.rs:23–42) that concatenates `init::check_init`,
`contracts::check_contracts`, `contracts::check_program_exit` and
`lifecycle::check_lifecycle` so the pipeline call site is unchanged — a
coherent thin seam, and the three owning modules have disjoint responsibilities
(E4505 definite-init, E4507 contracts + E4508 exit, E4509 lifecycle) that share
`init::solve_body`'s `FlowState` rather than reimplementing a dataflow. The
cost is that `solve_body` runs three times per body (Finding 10), and that
`init.rs`/`contracts.rs`/`lifecycle.rs` have **no unit tests of their own** —
all 31 tests live in `mir_init.rs`. That is a defensible arrangement but it
means a regression in `init::tracked_storage` or `contracts::proved` is only
caught through the orchestrator.

**Is the layering coherent?** Yes, with two structural soft spots. First, the
`analyses` crate is doing three jobs that `PROJECT_STRUCTURE.md` blurs: MIR
semantic passes (ownership/liveness/access/drops), a *second* dataflow family
for program storage (init/contracts/lifecycle, Phase 45), and a query/alias
infrastructure layer (`db`, `queries`, `alias`). The last is the only part with
a cross-pass consumer contract worth a module boundary of its own; today
`db` and `queries` are 1,022 lines of which the incremental half is unwired
(Finding 11). Second, `mir_loops` and `mir_parallel` are consumers of the
analysis results but live inside the producing crate with their own keying
discipline, which is where the `DefId`-vs-`BodyKey` drift enters.

## 4. Findings

**[P1] Ownership diagnostics are re-emitted once per fixpoint round — crates/analyses/src/mir_ownership.rs:179**

> **COORDINATOR VERIFICATION (2026-10-11): CONFIRMED, with a minimal reproducer.** A
> fixture `struct S { name: string }` with `let a = S { name: "x" }; let p = take(a);
> let q = take(a);` produces **two** byte-identical diagnostics from `tn check`:
> ``error[E0801]: use of moved value `%0` `` at `8:9`, twice. The duplication is invisible
> to the suite because `crates/driver/tests/ui.rs:102-108` asserts code *presence*, not
> count. (Incidental observation while reproducing: the message names the MIR temporary
> ``%0`` rather than the user's binding `a`, which is a separate diagnostic-quality
> defect worth its own P2.)

`check_body`'s `while changed` loop re-runs `transfer`/`transfer_term` over every
block on every round, and `errors` is a single `Vec` accumulated across rounds
with no reset or dedup (`&mut errors` is threaded in at mir_ownership.rs:144 and
pushed to at 179/186). Any function whose ownership dataflow needs more than one
round therefore reports each error N times, where N is the round count.
Concretely, `tests/move/use_after_move.tn` lowers to a single block whose
out-state goes from bottom to `{u: Moved}`, so pass 2 runs and the E0801 is
pushed twice; a loop body pushes three times. The directive harness
(`crates/driver/tests/ui.rs:102–108`) only checks that a code is *present*, so
the duplication is invisible to the whole `.tn` suite and to user-facing
`tn check` output. Fix: run the fixpoint to a stored fixpoint first (as
`init::solve_body` does, init.rs:179–209), then replay the stabilized states in
a second diagnostic-only pass that pushes into a fresh `Vec`.

**[P1] A by-value parameter's transferred drop obligation is never discharged — crates/analyses/src/mir_drops.rs:223**

`owned_local` answers `false` for any local with no defining rvalue
(`defs.get(&local)` → `None`), and MIR parameters have no defining statement:
`mir::lower` populates param locals straight from HIR `body.locals`
(crates/mir/src/lower.rs:350–363) and only lowers body statements
(crates/mir/src/lower.rs:366). So `obligations` (mir_drops.rs:231–262) can never
contain a parameter, and no `DropIfFlag` is ever emitted for one. Meanwhile the
caller's flag is *cleared* on the move (`mir::stmt_operands` yields the `Move`
argument, mir_drops.rs:318–322), so the value is dropped nowhere. Phase 9 §5.4
freezes "Drop obligations are exactly the initialized owned locals at function
exit (transferred by moves)" and §12 freezes "a parameter without
`read`/`write`/`move` owns its argument". The observable consequence is a
missing destructor: `tests/drop/drop_order_reverse_declaration.tn` shows a
`core.ops.Drop` implementation runs `print` on drop, so
`function take(h: Handle): void {}` + `take(move h)` silently skips it. Fix: seed
`owned_local` with `true` for `local < body.arg_count` (the ownership pass
already treats `def_point` = `ENTRY_POINT` for parameters, mir_liveness.rs:101),
gated on the parameter's declared access being `Owned`/`Move`.

**[P2] Dynamic-dispatch calls contribute no `modifies` effect to a callee summary — crates/analyses/src/alias.rs:545**

`summarize_body` has arms for `Rvalue::Call` (alias.rs:443) and
`Rvalue::CallClosure` (alias.rs:484) but none for `Rvalue::VirtualCall` /
`Rvalue::InterfaceCall`; both fall into the catch-all `Stmt::Assign(dst,
rvalue)` arm at alias.rs:523, which records only `reads` via `rvalue_locals`.
`mir_access::check_call_effects` translates a callee's `modifies` into
`CallerEffect { modify: true }` and classifies with
`alias::classify_conflict(access_write, read, modify)` (mir_access.rs:1094);
for a read access with `modify == false` that returns `NoConflict`. Scenario:
`function g(c: C): void { c.scale(); }` where `scale` is a `write self` virtual,
called as `g(c)` while a `read` region over `c` is live — `g`'s summary says
"reads param 0", so the caller reports nothing, even though `c` is mutated. The
same call written directly in the caller *is* caught, by
`push_dynamic_receiver_effect` (mir_access.rs:1159–1201), so the defect is
purely in the summary used for the transitive case. Fix: in `summarize_body`,
resolve the receiver contract exactly as `push_dynamic_receiver_effect` does and
insert the corresponding `modifies` `ParamPlace`.

**[P2] The vectorization verdict is keyed by `DefId` and derived from the wrong body — crates/analyses/src/mir_loops.rs:149**

`gating` returns `HashMap<(resolve::DefId, BlockId), bool>` (mir_loops.rs:145)
and, for each `FnLoops` (which is *per body*), resolves the body with
`mir.bodies.iter().find(|b| b.owner == func.owner)` — the **first** body with
that owner. `crates/codegen-llvm/src/body.rs:179` then looks the gate up by
`(owner, latch)`. For two monomorphized instances of one generic function the
map holds one entry per latch computed from instance A, and instance B's gate is
never computed; if their statement shapes diverge (e.g. one instance's body
carries a `StoreField`/`DropIfFlag` the other's does not, making
`stmt_is_effect` differ, mir_loops.rs:167–212) the `!llvm.loop
vectorize.enable` emitted for B is A's answer. `--emit-loops` has the same
`find` (crates/driver/src/pipeline.rs:1075). Fix: key the gate (and the
`--emit-loops` lookup) by `BodyKey`, which `BackendInputs` can carry alongside
the owner, or make `FnLoops` carry the `BodyKey` it was computed from.

**[P2] The drop verifier's exactly-once state is per block, and 3 of Phase 16 §5.8's checks are absent — crates/analyses/src/mir_drops.rs:443**

`verify_with` declares `dropped` and `moved_here` *inside* the `for block` loop
(mir_drops.rs:442–444), so both reset at every block boundary. A `Drop`/bare
`DropIfFlag` of the same local in two different `return` blocks is therefore not
a "double drop", and "drop of moved value" is only detected when the move is in
the same block. Phase 16 §5.8 also asks for "drop of uninit: `Drop` without a
dominating init" and "drop order: reverse declaration within a scope"; neither
is implemented anywhere in `verify_with`, and the missing-drop check
(mir_drops.rs:499–517) only tests body-wide existence. `elaborate` currently
emits only flag-guarded drops before each `return` (mir_drops.rs:397–411), so
this is a backstop gap rather than a live miscompile — but Phase 16 §9 DoD item
4 is "Verifier rejects hand-crafted invalid drop MIR", and the verifier cannot.
Fix: hoist `dropped`/`moved_here` out of the block loop, add a
dominating-init check over a dominator set, and add a reverse-declaration-order
comparison for drops sharing a block.

**[P2] `MaybeMoved` / E0803 has no test at all — crates/analyses/src/mir_ownership.rs:252**

Phase 9 §8 explicitly lists "use of an uninitialized local → E0803" and
"conditional move then unconditional use → E0803". A workspace-wide search for
`E0803` finds zero `.tn` fixtures that expect it (the only `tests/` hits are
prose comments; `tests/typepack/pack.tn` mentions it as a codegen ICE), and
`mir_ownership`'s 8 unit tests cover `State::join`, `descendant_state`,
`clear`, the payload-projection keying, and two Phase 28 payload-move cases —
none of which drives the `MaybeMoved` branch of a whole-local join across a
diamond. The one conditional-move fixture (`tests/move/pattern_move_use_after_
conditional.tn`) exercises the sub-place E2508 path, not the whole-local branch.
`MaybeMoved` is also the lattice element most at risk from the fixpoint-round
diagnostic duplication in Finding 1, because an unconverged state can produce
`Moved` (E0801) where the fixpoint yields `MaybeMoved` (E0803). Fix: add a
diamond compile-fail fixture and a unit test on `check_body`-level output.

**[P2] Escape and storage maps are keyed by body position, not `BodyKey` — crates/analyses/src/mir_escape.rs:31**

`EscapeInfo::escapes` and `param_escapes` are `HashMap<usize, …>` "by position
in `Mir::bodies`", and `mir_storage::analyze` reads them by `enumerate()`
position (mir_storage.rs:52–54), as does `mir_storage_boundary`
(mir_storage_boundary.rs:53). This contradicts the layering rule that analysis
maps are `BodyKey`-keyed (PROJECT_STRUCTURE.md:88) and creates a silent
misattribution if `Mir::bodies` ever gains, loses or reorders an entry between
the escape computation and the storage pass — `mir_drops::elaborate` already
mutates bodies (adding locals and statements) between the two, and the only
thing protecting the index today is that it adds no *bodies*. Fix: thread
`&BodyKey` into `EscapeInfo` and `StorageEntry` and key both maps by it.

**[P2] Liveness `use[b]` is the union of all uses, not upward-exposed uses, and the cross-check shares the same block model — crates/analyses/src/mir_liveness.rs:52**

`analyze_body` extends `block_uses[b]` with *every* statement's uses
(mir_liveness.rs:49–54), so a local defined before its use in the same block is
still treated as live-in. Phase 10 §5.1 defines `use[b]` as "locals used before
being defined in `b`". The result is sound but imprecise: it inflates
`live_in`/`live_out` and hence `loop_carried` (mir_liveness.rs:138–146), and
`loop_carried` is what switches an access region from an interval to a live-block
set in `collect_accesses` (mir_access.rs:628–635) and
`mir_parallel::access_spans` (mir_parallel.rs:346). The brute-force oracle that
is supposed to be an independent check (`brute_live_in`, mir_liveness.rs:346;
`block_use_def`, mir_liveness.rs:303) applies kills only at block boundaries and
counts all in-block uses, so it agrees with the implementation by construction
and cannot detect the deviation — a test that mirrors the implementation
(ENG-4.3). Fix: compute upward-exposed uses per block (scan statements, drop a
local once it is defined) and make the oracle statement-granular.

**[P2] `mir_init::check` re-solves the same must-dataflow fixpoint three times per body — crates/analyses/src/init.rs:95**

`init::check_init` (init.rs:95), `contracts::check_contracts`
(contracts.rs:143) and `lifecycle::check_lifecycle` (lifecycle.rs:67) each call
`solve_body` independently for the same `&MirBody`, and
`contracts::check_program_exit` solves the entry body a fourth time
(contracts.rs:348). Each solve runs a full greatest fixpoint over
`init`/`uninit`/`life` sets plus a statement replay. On a program with N bodies
this is 3N+1 fixpoints where 1N+1 suffices. Fix: have `mir_init::check` solve
each body once and pass `&Solved` into the three checkers (the signature already
carries everything `solve_body` needs).

**[P3] The incremental-invalidation surface is dead code — crates/analyses/src/queries.rs:23**

`call_graph` and `affected_bodies` have no caller outside `queries.rs`'s own
tests (verified by a workspace-wide grep). `Session::edit`
(crates/driver/src/session.rs:55–57) — the only other thing that bumps the
revision — is likewise never called; the pipeline spells
`session.db.advance()` inline and comments why
(crates/driver/src/pipeline.rs:1044–1046), and the only test of `edit` is a
revision assertion (session.rs:353). The practical effect is that the "incremental
core" invalidates exactly once per compile, at the `elaborate` boundary, and the
dependency-aware invalidation the module documents has never been exercised
against real content changes. Fix: either wire `affected_bodies` into the
per-body re-analysis decision (and delete it if that is not planned), so it
stops being untested API surface.

**[P3] `Db` is bypassed by three direct `mir_liveness::analyze` calls — crates/driver/src/pipeline.rs:1099**

The pipeline computes whole-program liveness four times: directly at
pipeline.rs:961 (for E4701), through `Db` at 987 (access) and 1047
(post-`advance` re-query), and directly again at 1099 (for
`--explain-parallel`). The direct calls defeat the documented
"demand-driven revision-stamped query cache" (PROJECT_STRUCTURE.md:46) and are
the reason `Db` looks like it caches more than it does. Fix: route 961 and 1099
through `session.db.liveness_all(&mir.mir)`; the E4701 site runs before
`advance()`, so it hits the same revision as the access pass and costs nothing
extra.

**[P3] The narrow-operand shim is applied to rvalue walks but not statement walks — crates/analyses/src/mir_drops.rs:318**

`cfg::narrow_rvalue_operands` freezes "no operands for raw-pointer rvalues"
(cfg.rs:42–48) and is used by liveness, ownership, access and alias *rvalue*
walks. But `mir_drops::elaborate` collects move sites with the full canonical
`mir::stmt_operands(stmt)` (mir_drops.rs:318), which for an `Assign` walks the
rvalue through `mir::walk::rvalue_operands` and therefore *does* see `Move`
operands inside `RawRead`/`PtrRead`/`MemCopy`/`SliceFromParts`. A drop flag is
cleared for a move the ownership analysis does not model, which can only
suppress a drop (leak) and never cause a double drop — conservative, but it is
exactly the "load-bearing narrow shim" that PROJECT_STRUCTURE.md:89–93 says must
be widened only as a spec change, and the two passes now disagree about which
rvalues have operands. Fix: apply `narrow_rvalue_operands` at the drop-site walk
too, or document why the drop pass deliberately uses the wider set.

**[P3] `--explain-memory` output is not sorted as Phase 15 §5.5 requires — crates/analyses/src/report.rs:19**

`explain_storage` iterates `entries` in insertion order (report.rs:18–25), which
is `mir.bodies` order then local declaration order
(mir_storage.rs:52–55). Phase 15 §5.5 freezes "--explain-memory ... Output is
stable and sorted by `DefId`/`LocalId`" and lists determinism as an invariant
(§6.6). The output *is* deterministic (no HashMap iteration feeds it) but it is
sorted by body position, not by `DefId`. Fix: sort entries by
`(function owner DefId, local)` before rendering, or record the ordering in the
phase document.

**[P3] Documented diagnostics with no emitter, and a stale Phase 13 banner — crates/analyses/src/mir_loops.rs:131**

Four codes the specs assign to this crate have no emitter anywhere in the
workspace: **W3401** ("loop not vectorized") and **E3401** (loop-analysis ICE,
Phase 34 §7), **N1500** ("selected storage for a value", Phase 15 §7), and
**E1303** (`for...in` on a non-iterable type, Phase 13 §7). The E1303 case is
the substantive one: struct `for...in` *is* rejected, but with **E2401**
(`tests/access/for_in_struct.tn:2`), a code owned by the iteration-protocol
range, so the Phase 13 banner's "struct `for...in` rejection unimplemented" is
now stale — it is implemented under a different phase's code. No `E1301`/`E1302`
fixture exists either; `for write` conflicts report as E1101/E1102, as the
banner says. Fix: either emit the documented codes from the passes that own the
decision, or correct the banners to name the codes actually emitted.

**[P3] Two Phase 12 §8 test-plan rows have no test — crates/analyses/src/mir_access.rs:1256**

Phase 12 §5.6 requires "an asserted test that sets conflicting storage decisions
and confirms the same conflict is reported"; none of `mir_access`'s 25 tests
constructs storage decisions at all (they all run `check_text` on source, with
`mir_storage` never in the picture). Phase 12 §8's "dynamic index conservatism"
row is likewise unrepresented: `AccessDecl::path` is a `Vec<DefId>` with no
index projection, so `a[i]` and `b[j]` on one base alias by construction
(`paths_overlap` on empty paths, alias.rs:82–85, tested only for the field
prefix case at alias.rs:721–748). Fix: add a unit test that builds two
`AccessDecl`s over `ReadTarget::Local` with a `HeapTraced` decision and one over
a `StackLocal` base and asserts the same E1101/E1102 code, plus a
dynamic-index alias case.

## 5. Spec conformance

Governing documents, in precedence order: `docs/plans/phase-09-whole-local-move.md`
(rev 3, Done), `phase-10-liveness-last-use.md` (rev 1, Done),
`phase-11-read-write.md` (rev 2, Done), `phase-12-access-analysis.md` (rev 1,
Done), `phase-13-loop-access-semantics.md` (rev 3, Done with recorded
deferrals), `phase-14-escape-analysis.md` (rev 3, **Partial**),
`phase-15-storage-analysis.md` (rev 1, Done with recorded deferrals),
`phase-16-owned-heap.md` (rev 8, Done with recorded deferrals),
`phase-23-advanced-alias-analysis.md` (rev 4, **Partial**),
`phase-34-autovec-advanced-simd.md` (rev 4, **Partial**),
`phase-47-async-parallel.md` (rev 57, **Partial**, increment ledger C.2b/D.2/E),
plus `phase-45` (E45xx) for `init`/`contracts`/`lifecycle`, `phase-25` rev 4
(handle groups) and `phase-27` rev 5 (handle storage carve-out).

Roadmap-claimed statuses versus the code:

- **Phase 12 (Done).** The §5.2 conflict matrix, dedup-by-`(a,b)` anchoring and
  canonical ordering are implemented (mir_access.rs:720–775, with
  `BTreeSet`/sorted iteration and `HashSet` dedup keys), and §6's "every reported
  conflict has an overlap point" holds by construction. What is weaker than
  `Done` implies: §5.6's GC-independence assertion has no test (Finding 16) and
  §5.5's dynamic-index conservatism is structural rather than tested.
- **Phase 15 (Done with recorded deferrals).** `Heap + Region` is absent as
  documented, and `--explain-memory` covers every user binding except
  `$`-temps, as §6.5 requires — but the output ordering contradicts §5.5
  (Finding 14), N1500 has no emitter (Finding 15), and the Phase 27 rev-5 handle
  carve-out inserts a step *before* §5.1's frozen `Stack + Local` branch
  (mir_storage.rs:84–101). That deviation is properly recorded: the code carries
  a `SPEC-GAP` comment (mir_storage.rs:80–83) and `docs/plans/CHANGELOG.md:8262–8270`
  records it against Phase 27 rev 5, explicitly stating "Phase 15 itself is
  unchanged; a future phase-15 revision should name the handle carve-out".
  Phase 15 is still at rev 1, so the frozen decision order and the shipped
  decision order still disagree on paper.
- **Phase 16 (Done with recorded deferrals).** §5.2's "drop at the end of the
  innermost scope, reverse declaration order" is implemented as "guarded drop
  before every `return`" (mir_drops.rs:392–411); the banner (rev 8) records and
  justifies this, so the banner and §5.2 have diverged. §5.8's five verifier
  checks are three (Finding 6). §5.4's drop-glue generation is *not* in this
  crate (it is in the backends), which the module doc states
  (mir_drops.rs:12–14) — correct, and consistent with `PROJECT_STRUCTURE.md`.
- **Phase 14 (Partial).** The banner lists returns, return-propagation, closure
  captures, heap stores and global/static stores as landed, and field-sensitive
  escape as deferred — accurate. But §2 scopes "Reasons for diagnostics" and §5.5
  freezes "Reasons drive `--explain-memory`" with a concrete
  `EscapeInfo.reasons` shape (§3), and `EscapeInfo` has no `reasons` field at all
  (mir_escape.rs:28–34). §4's `FnEscapeSummary` (`returns_param`,
  `allocates_heap`, `new_captures`) is likewise unimplemented; only
  `param_escapes` survives. Neither is mentioned in the banner's deferral list.
- **Phase 23 (Partial).** rev 4's closure-target union and call-return alias sets
  are implemented and unit-tested (alias.rs:907, 927; queries.rs:788–829), and
  the rev-3 receiver-effect refinement is consumed by access checking
  (mir_access.rs:1159–1201) with a dedicated test (mir_access.rs:1429). The gap
  is Finding 4: the same refinement is *not* propagated into the callee summary,
  so the `refine_access` path (§4) is under-approximate for dynamic dispatch
  one call removed. §5.5's `refine_storage` is wholly unimplemented — no storage
  pass consumes alias sets.
- **Phase 34 (Partial).** The banner accurately describes `mir_loops` as
  header/body/exits/preheader/best-effort induction plus a conservative verdict.
  §5.2 of the spec, however, requires the verdict to be derived from access
  analysis, alias analysis, escape and storage results; the implementation is a
  purely syntactic "no effectful statement" test (mir_loops.rs:131–140) that
  consults none of them, and the `!llvm.loop vectorize.enable` gate
  (codegen-llvm/src/body.rs:184–195) is therefore set without the alias proof
  §5.2 demands. Not unsound for LLVM (which runs its own runtime alias checks),
  but the verdict is not the specified one. §7's W3401/E3401 have no emitters.
- **Phase 47 (Partial).** `mir_parallel` implements C.2b's frozen edge table
  (read/read never orders; any other overlapping pair does; proven-disjoint
  stays independent; an unlocalized-effect node orders against every sibling)
  with one unit test per rule (mir_parallel.rs:803–908), and D.2's E4701 with
  three fixtures. Two §39 summary fields are approximated: `ParallelNode.reads`/
  `writes` are *indices into the body's access-declaration list*
  (mir_parallel.rs:58–60) rather than the place sets §3 names, and the module
  doc records this as the v1 rendering assumption
  (mir_parallel.rs:23–35) — recorded, not invented, which matches the ledger's
  "Node-scoped rather than interval-based access attribution remains with the
  per-iteration-node work".
- **Phase 13 (Done with recorded deferrals).** The banner's deferral list
  ("E1302/E1303 unlanded; struct `for...in` rejection unimplemented") is
  half-stale: the rejection exists but reports E2401 (Finding 15).
- **Phase 9 / 11.** Both conform in substance. One code-level divergence: Phase
  11 §5.3 says a `WriteAccess` to place `p` inside a live `ReadAccess` region on
  `p` is **E1001**; `check_stmt` never inspects `Stmt::WriteAccess`
  (mir_access.rs:818–867) and the case surfaces as E1101/E1102 through
  `check_conflicts`. Same rejection, different code.
- **E0803 code collision (pre-existing, cross-crate).** The ownership pass
  emits `E0803` for "possibly-uninitialized/moved" (mir_ownership.rs:223, 252,
  312) while `crates/link/src/lib.rs:7` and `crates/driver/src/pipeline.rs:31`
  reuse `E0803` for clang/link failures. A consumer cannot distinguish "the
  analysis rejected your program" from "the linker failed" by code.

## 6. Test coverage

**In-crate unit tests (168 across 14 files; `init.rs`, `contracts.rs`,
`lifecycle.rs`, `report.rs`, `lib.rs` have none).**

- `mir_init.rs` (31) — the strongest block: E4505 on diamonds, loops, joins,
  untracked bindings; E4507 requires/ensures including mutual-recursion
  termination; E4508 exit obligations including the once-per-storage rule;
  E4509 move/reassign/conditional states; and a
  `rvalue_uses_matches_pre_split_coverage_per_variant` guard
  (mir_init.rs:748) that pins the pre-split walker coverage variant by variant.
- `mir_drops.rs` (26) — obligation predicates (literal vs owned aggregates,
  tuples, enums, slices, `Optional` payloads), flag synthesis on conditional
  moves, partial-field-move obligations, and the E0903 verifier's five
  rejections. Notably *absent*: any test that a parameter is dropped.
- `mir_access.rs` (25) — heavy on Phase 23/25/45 (call effects, closure-target
  union, return-alias linking, handle alias groups, E4506 storage matrix) and
  on Phase 13 regression pairs. Thin on the plain local-place E1101/E1102
  matrix, which is covered only by `.tn` fixtures.
- `alias.rs` (16) — overlap/prefix rules, `classify_conflict` truth table,
  opaque-union behavior, `modifies` field paths, effect propagation through
  calls, closure-target union, `fresh`, `class_overlap`, storage effects, and
  the `CancellationObservable` producer.
- `mir_liveness.rs` (3) — a diamond, a loop and a 3-way join, each with both
  hand-computed expectations and a path-enumeration cross-check. Good shape,
  but the oracle shares the implementation's block-level use/def model
  (Finding 9), and `last_use`/`def_point` have no cross-check at all.
- `mir_loops.rs` (4), `mir_parallel.rs` (8), `mir_storage_boundary.rs` (9),
  `mir_storage.rs` (10), `mir_escape.rs` (8), `mir_ownership.rs` (8),
  `queries.rs` (15), `db.rs` (3), `cfg.rs` (2).

**Driver-side.** `crates/driver/tests/mir_markers.rs` is a single end-to-end
test that `cancellation.check()` lowers to the MIR `CancelCheck` marker and
counts the marker occurrences — it pins the Phase 47 §35.2 producer that
`alias.rs:394` consumes, but it does not assert anything about the effect
summary. `crates/driver/tests/codegen.rs` carries the C/LLVM differentials that
back several analysis decisions (e.g. the Phase 13 rev-2 loop-region regression
pair described in `mir_access.rs:1387–1426`, and the Phase 27 rev-5 handle
storage survival test recorded at `docs/plans/CHANGELOG.md:8255–8261`).

**`.tn` diagnostics by range.** E0801: 4 fixtures (`move/use_after_move.tn`,
`move/move_twice.tn`, `move/handle_use_after_move.tn`,
`layers/core_ops_drop_moved.tn`). E2507/E2508/E2509: 6. E1001: 3
(`access/read_mutation.tn` + two class-handle fixtures). E1101/E1102: 7.
E1103: 1. E1501: 4. E2001: 3. E4505: 4, E4506: 5, E4507: 5, E4508: 2, E4509: 6.
E4701: 3. **E0803: 0. E0804: 0. E0903: 0 (unit tests only, appropriate for an
ICE code). E1301/E1302/E1303: 0.**

**Important analysis behaviour with no test.**

1. Whole-local `MaybeMoved` / E0803 — the diamond join that produces it, both as
   a unit test and as a fixture (Phase 9 §8 rows 2 and 3). Finding 5.
2. Duplicate-diagnostic suppression — nothing asserts an error is reported
   exactly once, which is why Finding 1 is invisible. `ui.rs:102` checks
   presence only.
3. Parameter drop obligation — no test moves a `NeedsDrop` value into a
   by-value parameter and observes the destructor. Finding 2.
4. The transitive dynamic-dispatch modify effect (a callee that mutates through
   a `write self` virtual call, invoked from a caller with a live `read`
   access). Finding 4. The same-body case *is* tested
   (mir_access.rs:1429), which makes the omission precise.
5. `mir_loops` gating across two monomorphized instances of one generic
   function. Finding 4's sibling. `mir_loops` has no test for `gating` at all —
   `analyze`/`vectorize_legal` are tested, `gating` (mir_loops.rs:145) is not.
6. Recursive and mutually-recursive termination for `mir_loops::dominators` and
   `mir_parallel::region_blocks`/`region_exit_block` (the latter two are plain
   BFS with a `seen` list; `region_exit_block` can return `None` and the caller
   silently `continue`s, mir_parallel.rs:389, dropping the whole region from
   the DAG).
7. Phase 12 §5.6's GC-independence invariant and §5.5's dynamic-index
   conservatism. Finding 16.
8. Phase 14 §8's "recursion terminates and yields a conservative summary" row
   has no direct test (the `return_alias` recursion test in queries.rs:811
   covers a different analysis), and §8's `EscapeGlobal`/`EscapeHeapStore` rows
   are covered only by whole-program `has_kind` predicates, not per-local ones.

## 7. Risks and technical debt

Ranked, highest first. Owners/triggers are named only where the docs name one.

1. **Drop-obligation hole for by-value parameters (Finding 2).** No owner or
   trigger is recorded in Phase 16 §12 or the banner. Observable today through
   any `core.ops.Drop` implementation, which `tests/drop/*` shows is a supported
   and print-observable surface. This is the highest-risk item because it is a
   *missing* destructor, not an extra one, so it fails silently.
2. **Duplicate ownership diagnostics (Finding 1).** No owner recorded. Bounded
   blast radius (only erroneous programs) but affects every one of them, and the
   multiplicity depends on fixpoint round count, so the same program can print
   different numbers of copies after an unrelated MIR-shape change.
3. **Summaries under-approximate dynamic dispatch (Finding 4).** Owner: Phase 23
   (its banner lists "points-to for handles and storage refinement remain open";
   the transitive receiver-modify gap is *not* in that list, so it is currently
   unowned). Trigger: any program that mutates through a virtual/interface call
   behind a function boundary while an access region is live.
4. **`DefId`-keyed and body-index-keyed analysis maps (Findings 5, 8).** Owner:
   unspecified. Both are latent — they only bite when bodies are added, removed
   or reordered, or when two monomorphized instances diverge in shape. The
   trigger for #5 is any generic function whose instances lower different
   statement kinds; the trigger for #8 is any future pass that inserts bodies
   between the escape and storage phases.
5. **Drop verifier cannot reject hand-crafted invalid MIR (Finding 6).** Owner:
   unspecified. Low current risk because `elaborate` emits only guarded drops,
   but it removes the backstop Phase 16 §9 relies on.
6. **`MaybeMoved` untested (Finding 7).** Owner: Phase 9. Compounded by risk 2:
   an unconverged state can turn an E0803 into an E0801, so the untested branch
   is also the one most likely to be mis-reported.
7. **Three redundant fixpoints per compile (Finding 10) plus four whole-program
   liveness computations (Finding 12).** Performance debt; no escalation path.
8. **The unwired incremental core (Finding 11).** `db` + `queries` are 1,022
   lines whose differentiating feature (dependency-aware invalidation) has never
   run against a real content change. Either the incremental story is real and
   unwired, or the module is larger than its contract.
9. **Recorded, owned deferrals that this crate's users must keep in view**
   (all with named owners; listed so the coordinator can see them):
   Phase 23 field-sensitive escape and alias sets (Phase 14 banner deferral,
   owner Phase 23); Phase 15 `Heap + Region` selection (owner Phase 21); Phase
   16 enum drop glue blocked on a concrete enum layout (recorded gap **P0-2**,
   owner: "blocked on a concrete enum layout"); Phase 16 deterministic
   reclamation — owned allocations still use the GC heap so `tn_dealloc` is a
   nop, which is the *only* reason Finding 2's leak is not currently observable
   as memory growth; Phase 47 increment I's worker pool and node materialization
   (owner Phase 47); Phase 34 half/bfloat16 (owner Phase 34 with Phase 33,
   trigger: a software-emulation strategy or the §12 feature-guard decision).

## 8. Recommendations

Top five, smallest coherent change first.

1. **Fix the ownership fixpoint's diagnostic accumulation**
   (`mir_ownership.rs:169–194`). Compute to a stored fixpoint, then replay the
   stabilized `in_state`/`out_state` in a second pass that pushes into a fresh
   `Vec`. ~15 lines, no API change, and it is the only finding that changes output
   for currently-shipping erroneous programs. Add a fixture-level regression by
   asserting an exact diagnostic count (e.g. a `--check` snapshot in
   `driver/tests/ui.rs`, or a unit test on `check_ownership` returning
   `errors.len() == 1` for a straight-line move error).
2. **Discharge the parameter's drop obligation** (`mir_drops.rs:221`). Seed
   `owned_local` with `true` for `local < body.arg_count` when the declared
   access is `Owned`/`Move`, and add a `tests/drop/` fixture that moves a
   `NeedsDrop` value into a by-value parameter and asserts the destructor runs
   exactly once. Closes Finding 2 and the largest test gap at once.
3. **Give `mir_escape`/`mir_storage`/`mir_storage_boundary` `BodyKey` keys, and
   give `mir_loops::gating` a `BodyKey` key.** Findings 5 and 8 are the same
   change in three places, they are mechanical, and they remove the class of
   silent misattribution that `DefId`/index keying permits. `BackendInputs`
   already carries the owner; adding the `BodyKey` alongside it is a
   cross-crate coordination item (see the note to the coordinator).
4. **Propagate the dynamic-dispatch receiver effect into `summarize_body`**
   (`alias.rs:523`). Extract the contract lookup that
   `push_dynamic_receiver_effect` (mir_access.rs:1159) already performs into a
   shared helper and call it from the catch-all arm, so a callee summary records
   `modifies` for a mutating virtual/interface receiver. Add the transitive
   fixture (callee mutates, caller has a live `read`) next to the existing
   same-body test at mir_access.rs:1429. Closes Finding 4.
5. **Test `MaybeMoved` and fix the drop verifier's block scope.** Add a diamond
   compile-fail fixture for E0803 plus a `check_body`-level unit test, and hoist
   `dropped`/`moved_here` out of the block loop in `verify_with`
   (`mir_drops.rs:442`) so exactly-once is actually checked across blocks. These
   are the two remaining correctness-critical gaps and both are small.

**Cross-crate note for the coordinator.**
`crates/codegen-c/src/lib.rs:30` declares `loop_gating` in `BackendInputs` and
never reads it — dead field, worth deleting or wiring when recommendation 3
lands. The E0803 code collision between `mir_ownership` and `crates/link` /
`crates/driver/src/pipeline.rs` is a cross-crate numbering issue, not fixable in
this crate alone.
