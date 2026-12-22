# Phase 47 — Async, Concurrency & CPU Parallelism

> **Revision:** 84 · **Spec:** frozen
> **Implementation status:** Partial — rev84 external-event park/wake and awaiting-parent propagation implemented; Windows/Linux O0/O2 GC/no-GC verified and complete prepared-provider Windows gate passed (docs/status/net-async-events.md). rev 83 output-access-preserving cold tasks, real suspension and inferred suspension/I/O effects are implemented; dedicated Windows/Linux O0/O2 GC/no-GC matrices pass. The complete prepared-provider Windows gate passes; delivery evidence and remaining known risks: [async full gate](../status/async-full-gate.md). Historical status: [`docs/status/phase-47.md`](../status/phase-47.md).

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 80 (frozen) - rev 80 makes a field of a global or static aggregate a place of the region DAG (analysis only; the write-back still stores the whole aggregate, so a region executor needs a per-field store first); rev 79: rev 79 names the environment a closure borrows as places of the enclosing function: a call through a closure with by-reference captures reads or writes the locals those captures are the address of; a closure that passes its environment on stays unlocalized; rev 78: rev 78 propagates a callee's storage/opaque/cancellation effects to its caller and localizes a dynamic call by the enumerated targets of its slot (a host-implementable interface stays unlocalized); rev 77: rev 77 gives the effect summary of a body that makes a virtual or interface call the unlocalized opaque effects, so its callers stay ordered against program storage the targets may write (a soundness fix of rev 75); rev 76: rev 76 localizes a closure call whose targets are known: when every target has an effect summary and none touches its environment by reference, the call is ordered by the closure's own parameter, storage and opaque effects like a direct call; a closure that captures by reference, an unknown target, and virtual/interface calls still order against every sibling. CHANGELOG 2026-11-28.
> **Revision:** 75 (frozen) - rev 75 makes program storage (a global or a local `static let`) a place of the region DAG: direct loads, stores, moves and `address_of` and a resolved callee's storage effects order the nodes that touch one storage place with a write; nodes on different storage stay independent. Direct accesses to a global in a node were not ordered at all before. Opaque effects, escaping parameters and closure/virtual/interface calls still order against every sibling; the completeness cross-check covers storage. CHANGELOG 2026-11-28.
> **Revision:** 74 (frozen) - rev 74 extends the edge-completeness cross-check to write-after-read: a write in a node of a place an earlier node of the same region read, when that read reaches the write with no whole write in between, must be ordered after it by a chain of edges, or E4716 is reported; the verifier now covers all three data dependences and stays silent on a correct analysis. CHANGELOG 2026-11-28.
> **Revision:** 73 (frozen) - rev 73 extends the edge-completeness cross-check to write-after-write: a write in a node of a place an earlier node of the same region also writes must be ordered after it by a chain of edges, or E4716 is reported; silent on a correct analysis. CHANGELOG 2026-11-28.
> **Revision:** 72 (frozen) - rev 72 adds `std.parallel.flatten_failures` and `FlatFailure<E>`: the failures of regions nested one level deep, flattened in canonical order with the path of node ordinals that names each (`[1, 0]` is `N1.N0`); the failure of a nested region stays the ordinary error of its outer node (rev 70) and nothing flattens implicitly; leaf errors are copied (`E.Copyable`). CHANGELOG 2026-11-28.
> **Revision:** 71 (frozen) - rev 71 adds the edge-completeness cross-check to the **E4716** verifiers: from reaching definitions on the MIR CFG, every use in a node of a place defined in an earlier node of the same region must be ordered after it by a chain of edges, or the analysis lost an edge and E4716 is reported; read-after-write only, silent on a correct analysis. CHANGELOG 2026-11-28.
> **Revision:** 70 (frozen) - rev 70 names a nested region's nodes by path (`N1.N0`, `N1.N1.N0`): a region inside a node of another region is a value of that node, its nodes are named by the enclosing node's path followed by their own canonical id, a top-level region keeps `N0`, `N1`, ...; ids stay dense and local per region, `ParallelNodeId` and the runtime are unchanged, and `--explain-parallel` prints the path and an `inside region` note. CHANGELOG 2026-11-28.
> **Revision:** 69 (frozen) - rev 69 implements the edge reasons and the first variant of **E4717** in `--explain-parallel`: each dependency names why it exists (read/write after write/read with the place, `join;`, or an effect no place names), and a region of two or more nodes left at static width 1 prints the performance note with its critical chain; the adaptive-serial-fallback and width-limit variants stay unimplemented. CHANGELOG 2026-11-27.
> **Revision:** 69 (frozen) - rev 69 (2026-11-29): `core.cancellation` also exports `CancelToken` (Phase 51 section 2.23), a library handle to a shared irreversible flag; `cancellation.check()` does not observe it (H3b stays open). CHANGELOG 2026-11-29.
> **Revision:** 68 (frozen) - rev 68 implements increment H4: **E4716** (a region's node ids out of canonical order, or a node starting after another node of its region recorded its failure) and **E4712** (a cancellation exit that leaks or double-drops what the iteration owns) are reported by verifiers over the lowered MIR; P47.6.14 closes. CHANGELOG 2026-11-27.
> **Revision:** 67 (frozen) - rev 67 implements increment H3a: `cancellation.check()` directly in the body of a pooled `parallel for` observes the cancellation of its iteration (a failure recorded at a lower index) and leaves through the body's exit, so owned values drop once; a checkpoint elsewhere still observes nothing (H3b). CHANGELOG 2026-11-26.
> **Revision:** 66 (frozen) - rev 66 implements increment H2a: `parallel { }` as a value; a node-level `try e else return` records the node's canonical id and ends the region (fail-fast, owner decision D9 A); `Result<void, ParallelFailure<E>>`; nested ids and `SkippedDependency` wait for data-flow DAG edges (H2b). CHANGELOG 2026-11-26.
> **Revision:** 65 (frozen) - rev 65 implements increment H1: `parallel for` is accepted as a value; each iteration-level `try e else return` in its body records the error with `std.parallel.record_failure` and ends the iteration, and the loop is `Result<void, ParallelFailure<E>>` (`begin_failures`/`finish_failures` around it); two error types are E0301, a `T?` residual E0316, a residual outside the iteration level stays E4719. CHANGELOG 2026-11-26.
> **Revision:** 64 (frozen) - rev 64 specifies increment H1 (**specified, not implemented**): in a `parallel for` body the residual `try e else return` means *this iteration fails with that error*; a body with such a residual makes the loop an expression of type `Result<void, ParallelFailure<E>>`, one `E` per region (a mismatch is E0317), a `T?` residual and every explicit `return`/`break` stay E4719; `ParallelNodeId`, `NodeFailure<E>`, `ParallelFailure<E>` live in `std.parallel`; `primary` is the lowest-indexed failure under the prefix rule, `others` is best effort and sorted, never recording cancellation-induced failures. Until implemented, the residual form in a `parallel for` body is E4719 (it silently swallowed the error: A47-17). CHANGELOG 2026-11-26.
>
> **Revision:** 63 (frozen) - rev 63 (increment H0) adds **E4719**: a `return`, or a `break` that would leave the loop itself, in the body of a `parallel for` is rejected (the body is outlined and neither has a meaning there); `continue` ends the iteration; a nested loop's `break`, a closure's `return` and a `return` in a `parallel { }` region are unchanged. CHANGELOG 2026-11-26.
>
> **Revision:** 62 (frozen) - rev 62 adds the end of a channel to increment F: `Channel<T>.close(write self)` (idempotent; queued elements stay receivable), `is_closed(read self): bool` and `receive_or_closed(write self): T?` (blocking, `none` once closed and drained). A `send` on a closed channel and a `receive` on a closed, drained channel terminate the process (the operations have no result to carry a refusal). No syntax and no code change; CHANGELOG 2026-11-21.
>
> **Revision:** 61 (frozen) - rev 61 renames two surface forms by owner decision (2026-11-14, surface review): the lexical phase boundary `sync;` becomes `join;`, and the structured async scope `task_scope { ... }` becomes `concurrent { ... }`. The semantics are unchanged - `join` is still a `parallel` region's lexical DAG phase boundary with E4708 for a divergent or misplaced use, and `concurrent` is still the structured async lifetime with E4705 for nesting inside `parallel` - and both remain contextual words, recognized only by their following `;` or `{`. The rename also covers the diagnostic texts (E4705, E4708), the HIR/MIR node name (`Join` for the old `Sync`), the printer and the `--emit-hir` dump. Migration: the fixtures under `tests/parallel/` and the E4705/E4708 comments.
> **Revision:** 60 (frozen) — rev 60 aligns the text with the implementation; (A47-06, A47-09) The `ParallelAccessSummary{reads,writes,moves,effects}` of §3/§14 is conceptual: the realized types are `ParallelNode`, `NodeEffects` and `ConflictResult` in `analyses/src/mir_parallel.rs`. The statements that no multi-worker dispatch is exposed are obsolete: `tn_parallel_for` dispatches on the runtime pool, concurrent dispatch is opt-in through `TN_PARALLEL_WORKERS`, and `--parallel=deterministic` sets the worker override to one. In §7, **E4702**/**E4703** are emitted (thread-capture checks), and **E4710** (needed before a pooled consuming `of`), **E4711**, **E4712** and **E4716** (increment H, failure aggregation and cancellation cleanup) are *reserved*: no check emits them yet. CHANGELOG 2026-11-06.
>
> **Revision:** 59 (rev 59 adds the **`@thread_follows`** declaration attribute — A50-owning-storage-02, RC-09, P50.5.2.4, CHANGELOG 2026-10-17. It is the positive analogue of `@thread_bound` for a declaration whose thread properties are those of its **type arguments**: the declaration's own fields leave the derivation, and each property is the corresponding property of the arguments — `ThreadTransferable(D)` holds iff **every** type argument is transferable, `ThreadShareable(D)` holds iff every type argument is shareable (a declaration with no type argument is vacuously both). It differs from `@thread_safe`, whose two properties agree (both iff every argument is both). `UniquePtr<T>` is its first user (Phase 50 §5.2/P50.5.2.4): the structural derivation read `NonNull<T>` as transferable-but-not-shareable and discarded `T`, so `UniquePtr<T>` was `(true, false)` for every `T` — wrongly accepting a `UniquePtr<@thread_bound>` across a worker boundary and wrongly refusing to share a `UniquePtr<i32>`. No other rule changes.
> **Revision:** 58 (frozen - rev 58 makes multi-thread dispatch **opt-in** (A47-01, RC-07): without `TN_PARALLEL_WORKERS` the runtime does not install the hosted thread backend, so every construct runs the design §46 legal sequential schedule and the §1 stage gate holds until A18-01, A18-03, A45-03, A47-02 and A50-owning-storage-02 are closed; rev 57 decides the region node plan's materialization: outline each node as a private function taking the region's captures (reusing the `tn_parallel_for` closure-pair machinery), with the dispatch emitted from the backends and the region DAG computed in the driver and threaded to `BackendInputs`; rev 56 makes a `parallel for` region one DAG node whichever schedule it runs: the region's form is the single-statement shape and both paths expand it, so MIR emits one `ParallelNode` for the whole body rather than one per statement the lowering produced - the report shows the source's node shape again, and a pooled region no longer reports a spurious static width; rev 55 lands the pooled range form's meaning: the body binds the iteration *index* (`in` is the index form) and the trip count is the range's `Len`, the primitive the serial `for` compares its index against, so every bound width pools and a non-zero lower bound means what it means serially - together with the by-reference capture's place binding (`Rvalue::EnvAddr`), without which a compiler-known operation on a captured receiver (`Atomic<T>`, `Shared<T, Policy>`) acted on a copy of it; rev 54 lands the per-slot `local`/`reduce` views: in a pooled `parallel for` a binding the body touches becomes one cell block in the enclosing frame, sized by the participating count the pool will use and seeded from the combine's identity where it has one (from the binding's value for an idempotent combine), the outlined body reads and writes its own slot's cell (so the declared combine survives the outline), and a reducer's cells are folded through that combine in slot order at the join with the binding's own value applied once - the value is the serial one at any granted capacity (6 invariants 6-7); a slot-local takes the same storage with no fold, an element the drop analysis cannot duplicate trivially keeps the serial schedule, and the rev-51 plan's `Array<T>` is reconciled with the typed cell block that landed; rev 53 lands the two compiler-known nodes the per-slot views' lowering needs: the pool slot and the participating count, as `Rvalue::ParallelSlot` and `Rvalue::ParallelWorkers`, emitted by both backends as the runtime's own `tn_parallel_current_worker()` / `tn_parallel_workers(count, grainsize)`; they are **inert**, since no lowering constructs them yet, so no compiled program changes; rev 52 lands the runtime half of the per-slot views: `tn_parallel_workers(count, grainsize)` answers the participating slot count a pool call will use, ensuring the backend first (which the rev-51 capacity-node plan would have got wrong on a lazily-installed host), pinned by the pool test's prediction-versus-observation check; rev 51 (frozen - rev 51 records the **entry condition for the per-slot `local`/`reduce` views**, read from the runtime's own chunking contract (the slot a body observes, the `min(capacity, chunks)` participating count, and the four steps the compiler still needs), so increment E's last piece and increment I's remainder start from a verified plan; rev 50 (frozen — from `docs/design/typednative_async_parallel_final_design.txt` rev 2)

</details>
> **Dependencies:** Phase 12/23 (access & alias analyses, effect summaries), Phase 9/28 (whole-local & partial moves), Phase 35 (type properties, for thread-property derivation), Phase 45 (program storage lifecycle), Phase 39/41 (tuple packs/storage utilities, for `Atomic<T>`/`Channel<T>` libraries), Phase 40 (pinning, trusted boundary), Phase 42 (Layer C builder interplay for executors)
> **Inputs:** `parallel`/`parallel for`/`concurrent`/`spawn`/`join`/`await` sources; `ParallelAccessSummary`; thread-property derivation
> **Outputs:** static-DAG parallel regions with implicit join, `parallel for` data parallelism, reductions/`local`, cancellation safepoints, `Result<T, ParallelFailure<E>>`, executor runtime, `ThreadTransferable`/`ThreadShareable` properties, `--explain-parallel`/`--parallel=deterministic`
> **Estimated effort:** 16–24 weeks (increments A–J; intentionally the largest phase in the roadmap)

---

## 1. Objective

Introduce the concurrency/parallelism model as **separate axes**: `async` = suspension only; `parallel` = structured CPU/dataflow parallelism whose DAG edges derive from `read/write/move` access, alias analysis, and declared effects (the canonical serial interpretation preserved); `concurrent` = structured async lifetime; scheduling/placement belong to the runtime/executors. Ordinary memory is **data-race-free**; `move` never implies thread safety; GC/lifetime strategies never imply concurrency safety. Async lowering (coroutine frames) is included as suspension semantics; a parallel CPU executor ships the runtime.

<a id="P47.1.gate"></a>

**Stage gate (frozen sequencing):** language-surface and analysis work (increments A, C, D-analysis) may proceed while the runtime is single-threaded **only in sequential-execution correctness mode**. Codegen/runtime that actually dispatches concurrent nodes (increment B dispatch) is gated on thread-safe runtime foundations (TLS regions, per-thread GC roots/stack scan, synchronized alloc lists — Phase 18's documented "single-threaded" frozen assumption is superseded by this phase's spec change, recorded in CHANGELOG). Until then, every parallel construct lowers to the legal sequential schedule (§46), which must be observably equivalent.

> _Estado de implementação: ver [status](../status/phase-47.md#7-movido-da-spec)._

---

## 2. Scope

**In scope**
- Surface: `async`/`await`; `concurrent`/`spawn`; `parallel`/`parallel for` (+ options `workers`, `on`, `require`, `grainsize`); `join;`; `let local`; `let reduce … with op`; `cancellation.check()`.
- `spawn` resolution: one surface keyword, resolved by nearest enclosing structured scope (`concurrent` → `AsyncSpawn`, suspensible; `parallel` → `ParallelSpawn`, CPU DAG item); no unscoped `spawn`; `concurrent` cannot nest inside `parallel` (v1).
- Static-DAG semantics (`parallel { … }`), dependency rules (read/read = parallel; conflicting overlap ⇒ edge; proven disjoint ⇒ no edge), `ParallelAccessSummary{reads,writes,moves,effects}` incl. `CancellationObservable`.
- `parallel for`: iterable evaluated once, logical iteration identity, unspecified physical order, implicit join; cross-iteration conflicting ordinary writes rejected (choose reduce/Atomic/Shared/disjoint partitioning/messages); disjoint-write primary path; consuming (ownership-decomposing) iteration via the ordinary consuming-iterator protocol; adaptive granularity; `grainsize` as hint.
- Shared memory: `ThreadTransferable(T)`/`ThreadShareable(T)` derived compiler properties (not user interfaces in v1), `@thread_bound`; `Shared<T, Policy>`/`Mutex`/`RwLock`/`Barrier`/`Semaphore`/`Channel<T>`/`Atomic<T>` (default `SeqCst`; explicit orderings; size/alignment validity check); no `shared` Access qualifier; libraries vs compiler boundary (ECS stays a library; disjointness via iterator metadata).
- Reductions: `let reduce` requires a **pure, associative combine operator under real runtime semantics** (trapping/checked `+` rejected; `wrapping_add`/`wrapping_mul`/saturating/bitwise/min/max legal); views cannot escape the region; **reduce is bit-for-bit deterministic in any build mode** (§ invariant 13); FP reduction requires explicit relaxed/`@fast_math` permission, otherwise runs sequentially; non-associative reducers vary with combine-tree shape (documented, not a bug).
- Failure/cancellation: node terminal states `Succeeded/Failed/Cancelled/SkippedDependency`, transitional `CancelRequested` (may still end `Succeeded` if it completes before a safepoint); **mandatory safepoints** (node schedule start; `parallel for` chunk start/end; blocking channel/Barrier ops; dynamic-work dequeue) + explicit `cancellation.check()` (intrinsic carrying `CancellationObservable`, no side-effect reordering across it); cancellation is **not rollback**; `ParallelFailure<E>{primary, others}` canonically ordered (source-order tie-break; counts of cancelled/skipped move to non-contractual `ParallelExecutionStats` diagnostics); result model `Result<T, ParallelFailure<E>>`; `panic` stays abort.
- Memory model: happens-before rules (DAG edge, join, `join`, Mutex, Channel, Barrier, Atomic ordering).
- Runtime: `ParallelRuntime` (default executor, work-stealing scheduler, `SystemTopology` runtime info), `CoreGroup`, placement `Prefer`/`Require`; single-thread fallback must be correct (sequential topological schedule); nested regions inherit executor.
- HIR/MIR: `HirParallelRegion/ParallelFor/AsyncSpawn/ParallelSpawn/Join/LocalBinding/ReductionBinding`; MIR `ParallelRegionBegin/Node/Join/Spawn/Phase/For/Local/Reduction/CancelCheck` with `canonical_id`, access/effect summaries, capture sets, cancellation points; parallel MIR verifier.
- Tooling: `--explain-parallel`, `--parallel=deterministic` (canonical schedule; for non-associative reducers reproducibility is per fixed configuration only), DAG dump; future trace/replay noted but not required.

**Out of scope**
- Async *lowering strategy decisions* beyond "semantics-preserving coroutine representation" (stackless vs heap frame is an implementation choice); internal frame pinning is a compiler detail.
- Detached tasks; `exit()` semantics; preemptive cancellation; trace/replay implementation (future tooling).
- Registry/executor implementations beyond the shared default pool; OS CPU exclusivity promises (`exclusive: true` rejected).
- General `?` propagation across parallel boundaries (relies on Phase 46 non-goals).
- Moving-GC/moving scheduling interplay: GC remains **non-moving** — the scheduler never relocates a pointee to move work.

---

## 3. Data model

```text
ExecutionScope     = sum { Async(task) | CpuParallel }
HirAsyncSpawn | HirParallelSpawn          // resolved per §4.1 of design
HirParallelRegion { nodes, options{workers?, on?, require?} }
HirParallelFor     { iterable, options{grainsize?}, pattern/body }
HirSync · HirLocalBinding · HirReductionBinding { op, identity, purity/associativity obligations }

ParallelAccessSummary { reads/writes/moves: RegionSet, effects: EffectSet(∪ CancellationObservable) }
Edge rule: overlapping storage — read/read ⇒ none; any other access pair ⇒ pred→succ; proven-disjoint ⇒ none; move+later access ⇒ ownership error or ordering edge.

MIR nodes carry: canonical_id (N0/N1/N2…; a node of a region nested in node N2 is named by the path N2.N0, rev 70: dense local ids, the path derived from the enclosing node), access_summary, effect_summary, capture_set, thread requirements, cancellation points, result slot.

ThreadTransferable(T) / ThreadShareable(T): compiler-derived properties (Phase-35 property algebra), orthogonal to Movable/FixedAddress/NeedsDrop/Pinned; `@thread_bound` derives non-transferable/non-shareable. Its positive analogue `@thread_safe` is the library's assertion that a *shared handle*'s own storage is internally synchronized: the declaration's own fields leave the derivation, and the type is transferable and shareable exactly when every type argument is both — `Arc<T>`/`ArcWeak<T>` are the first users, and it is what Phase 50 §5.4 conditions normatively (P50-07-R3). A second positive attribute, **`@thread_follows`** (rev 59), makes each property the **corresponding** property of the declaration's type arguments independently: the declaration's own fields leave the derivation, `ThreadTransferable(D)` holds iff **every** type argument of `D` is transferable, and `ThreadShareable(D)` holds iff every type argument is shareable (the all-type-arguments rule; a declaration with no type argument is vacuously both). It is what Phase 50 §5.2/P50.5.2.4 requires of `UniquePtr<T>` — transferable iff `T` is and shareable iff `T` is — its first user.

ParallelFailure<E> { primary: NodeFailure<E>, others: [NodeFailure<E>] }      // canonical order, deterministic core only
flatten_failures(read ParallelFailure<ParallelFailure<E>>) -> [FlatFailure<E>]   // rev 72: the nested level flattened, each with its node-ordinal path; E: Copyable
NodeFailure<E> { node: ParallelNodeId, error: E }
ParallelExecutionStats { cancelled, skipped, succeeded, … }                   // informational, no guarantees
ParallelNodeStates = Created→Queued→Running→(CancelRequested→) Succeeded|Failed|Cancelled|SkippedDependency
RegionStates       = Running | Failing | Cancelling | Joining | Succeeded | Failed
```

## 4. Interfaces

- **To Phases 12/23:** DAG construction consumes conflict queries — access/alias analyses must expose a queryable result (not only diagnostics) and `FnEffects` must be place-level with `OpaqueMemory/OpaqueIO/OpaqueGlobal` conservatively covering FFI/raw; `trusted` may refine summaries but never disables parallel safety.
- **To Phase 35:** `ThreadTransferable`/`ThreadShareable` derived properties join the type-property derivation pipeline (after effect summaries, before capture validation).
- **To Phase 45:** program storage participates via `StorageId`-keyed effects from Phase 45 (interlocked `PopMatrix`-style dependency); `let local` is execution-slot-local with compile-time escape rejection (not TLS, not Phase-45 globals).
- **To Phase 40:** `Pinned<T>`/`FixedAddress` survive scheduling; the scheduler may never relocate a pointee; `@fixed_address` interactions are verifier-rejected ("missing drop/pinned relocation").
- **To runtime-c (GC):** **spec change recorded:** Phases 18–21 single-threaded frozen assumptions are superseded for the parts this phase needs — TLS `tn_current_region`, per-thread stack roots, synchronized GC bookkeeping, STW handshake at collection; until those land, no multi-worker dispatch (Stage gate above). **Landed in phase-18 rev 5 (T-G13):** `tn_gc_thread_enter`/`tn_gc_thread_exit` per-thread roots, an atomic heap lock with atomic byte accounting, thread-local regions, and a cooperative stop-the-world park at every allocation; no multi-worker dispatch is exposed yet because increments A–J remain unstarted.
- **To backends (C + LLVM):** identical observable behavior — branch selected, RHS evaluation count, move state, destructor count, canonical failure order; one-worker and `--parallel=deterministic` runs are the differential baseline.
- **To driver:** new flags `--explain-parallel`, `--parallel=deterministic` (later `--parallel-trace/replay`), CLI parse additions.

## 5. Algorithm

By increments (design §63), each independently verifiable:

1. **A — Concurrency foundations:** derive `ThreadTransferable`/`ThreadShareable`; data-race-freedom memory-model rules; extend access/effect summaries (incl. `Opaque*` + `CancellationObservable`).
2. **B — Parallel runtime:** shared default executor, work-stealing queue, one-worker backend correctness; TLS/per-thread GC foundations gate concurrent dispatch.
3. **C — Parallel control flow:** parser/HIR/MIR for `parallel`, static DAG construction (§9 edge table), implicit join, canonical node IDs; `spawn` scope resolution (§4.1) and `concurrent`-in-`parallel` rejection.
4. **D — Parallel iteration:** `parallel for` semantics (single iterable evaluation; logical identity), cross-iteration conflict rejection, chunking, adaptive fallback, `grainsize` hint, consuming ownership decomposition.
5. **E — Parallel storage:** `let local` (slot-local, escape-rejected), `let reduce` (purity/associativity validation incl. trapping-arithmetic rejection; FP relaxed rules), escape/drop rules, integer reducers.
6. **F — Shared communication:** `Atomic<T>` (ordering set, backend validity), `Shared<T, Mutex/RwLock>` (protected reference must not escape the critical section), `Channel.bounded<T>` with `send(move …)`, `close`/`is_closed` and `receive_or_closed` (rev 62).
7. **G — Dynamic parallelism:** `spawn` (both forms), `join;` lexical phase boundary (statically unambiguous only), library `Barrier` integration.
8. **H — Failure & cancellation:** `ParallelFailure<E>` canonical aggregation (§37/§38 ordering), safepoint insertion (mandatory + `cancellation.check()`), cancellation drop glue, `SkippedDependency`, `else`-style structured join under failure.
9. **I — Placement & integration:** `on`/`workers`/`require`, `SystemTopology`/`CoreGroup`, async/`concurrent` integration (`await` never inside CPU parallel), Pinned/GC/FFI rules, `async` inside `concurrent` (suspensible children, join at scope exit).
10. **J — Tooling & optimization:** `--explain-parallel` DAG dump, `--parallel=deterministic`, nested DAG flattening/region fusion/node fusion/join elimination (optimization only), scheduler tracing hooks.

Edge cases pinned by design: overlapping cross-iteration writes rejected (not serialized); `require: true` fails when capacity cannot exist on a single-worker host; iterators without stable logical identity may not promise deterministic failure ordering; sparse launch windows after cancellation are visible in stats only.

## 6. Invariants

Design §64 core invariants (items as frozen there), with the verifier-relevant subset elaborated:
<a id="P47.6.1"></a>

1. `async` = suspension, never threading; `await` never permitted inside CPU parallel regions; `concurrent` never nested inside `parallel` (v1).
<a id="P47.6.2"></a>

2. `parallel` = structured CPU/dataflow parallelism with implicit join; may legally run fully sequentially; DAG edges derive from semantic accesses/effects; DAG preserves the canonical serial interpretation observably.
<a id="P47.6.3"></a>

3. `parallel for` rejects ordinary cross-iteration conflicts; disjoint writes preferred; consuming iteration must prove ownership decomposition via the general consuming iterator protocol.
<a id="P47.6.4"></a>

4. `move` ≠ `ThreadTransferable`; transfer/share are separate derived properties; synchronization types (`Shared<T>`) are not Access qualifiers; GC/Owned/Region/ARC never imply thread safety.
<a id="P47.6.5"></a>

5. Ordinary memory is data-race-free; unsynchronized conflicting access rejected unless ordering/disjointness proven (happens-before rules per design §32).
<a id="P47.6.6"></a>

6. `reduce` operators are pure+associative (real semantics; trapping `+` rejected); reduce is deterministic in any build mode; FP reduce without relaxed permission is not parallelized; relaxed reducers vary with tree shape (documented).
<a id="P47.6.7"></a>

7. `local` = slot-local, not TLS; lifetime ends at the join; no escape.
<a id="P47.6.8"></a>

8. `join` = lexical phase boundary; dynamic barriers stay library-only.
<a id="P47.6.9"></a>

9. Cancellation cooperative, observed only at mandatory/explicit safepoints (never per-backedge, never preemptive); `CancelRequested` transitional; drop glue runs at the observing safepoint; cancellation is not rollback.
<a id="P47.6.10"></a>

10. One surface `spawn`, two constructs; no unscoped `spawn`; spawned/live DAG children never outlive the region.
<a id="P47.6.11"></a>

11. Failures: `Result` (recoverable) vs `panic`/abort; multiple failures retained; canonical (DAG-order) aggregation, never completion-time; indexed iterations ordered by logical index.
<a id="P47.6.12"></a>

12. Executors decide resource policy; topology runtime-only; placement explicit/optional (`Prefer`/`Require` at executor creation, never an OS exclusivity promise); nested regions inherit executor, no private pools.
<a id="P47.6.13"></a>

13. One-worker execution correct; deterministic mode reproducibility is per fixed configuration for non-associative reducers.
<a id="P47.6.14"></a>

14. Parallel structure explicit in HIR/MIR long enough for analysis/optimization; structured lifetime (task/parallel region) enforced; LGTM-only constraint: verifier rejects the design §52 list.

## 7. Diagnostics — reserve `E47xx`

| Code | Meaning |
|---|---|
| E4701 | overlapping cross-iteration ordinary write in `parallel for` (with remedies: reduce/Atomic/Shared/partitioning) |
| E4702 | value not computable cross-worker — `ThreadTransferable(T) = false` (`@thread_bound` reason cited) |
| E4703 | reference not shareable — `ThreadShareable(T) = false` for concurrent cross-thread read |
| E4704 | `spawn` outside any structured execution scope |
| E4705 | `concurrent` cannot be nested inside a `parallel` region (v1) |
| E4706 | `await` not permitted directly inside a CPU parallel region |
| E4707 | `local`/reduction view escapes the parallel region |
| E4708 | invalid `join` placement (divergent/conditional/not-lexical) |
| E4709 | invalid reduce operator (impure, trapping/non-associative, missing combine, FP without relaxed permission) |
| E4710 | invalid ownership decomposition for consuming `parallel for` (duplicate/unprovable element ownership) |
| E4711 | illegal cross-thread capture (structured task escape) |
| E4712 | missing cancellation drop glue / cancellation cleanup unsound (the drop verifier at a cancellation exit, rev 68) |
| E4713 | invalid executor/placement (`require` capacity cannot exist; `on` target mis-specified) |
| E4714 | `Atomic<T>` unsupported size/alignment/representation on target |
| E4715 | hidden critical-section escape (protected reference leaks past `Shared::write`) |
| E4716 | node lifecycle/verifier violation (successor-before-predecessor, dependent-after-failed; the aggregate's order is built by the runtime, rev 68; a use of a place another node defined, a write of one another node also writes, or a write of one another node read, with no edge chain between them, rev 71/73/74) |
| E4717 (perf note) | P47xx range: static width 1 (serialized-by-dependencies, critical chain shown - printed under `--explain-parallel` only, rev 69), adaptive serial fallback, width-limit summary (the last two not implemented) |
| E4718 | unrecognized `Shared<T, Policy>` locking policy (v1: `Mutex` or `RwLock`) |
| E4719 | `return`, or a `break` that leaves the loop itself, in the body of a `parallel for` (the body is outlined; `continue` ends the iteration); a residual `try ... else return` that is not at the iteration level of a `parallel for` used as a value (inside an inner loop, closure or nested scope), and the residual in the statement form |

Wording intent follows design §54/§55 exactly (`--explain-parallel` renders node/edge/width/critical-chain); numbering may batch-shift once at implementation (recorded in CHANGELOG).

## 8. Test plan

<a id="P47.8.diff"></a>

- **One-worker differential (P0 gate):** every construct — `parallel` DAG, `parallel for`, `local`, `reduce`, `join`, `spawn`, failure/cancellation — must be observably identical to and as the sequential schedule on both backends.
- run-pass: design §57–§62 final examples (static DAG, disjoint-write data parallel, reduction, local scratch, `Shared<Mutex>` stats, `ParallelFailure` ordering); `concurrent` join; nested parallel inheritance.
- compile-fail: E4701–E4716 and E4718 matrix incl. §56-rejected forms that are now formally errors (`shared` qualifier, `spawn_workers`, conditional barrier divergence).
- mir-check/verifier: design §52 rejection list; safepoint-placement checks; exactly-once destruction under cancellation.
- race-safety corpus: accepted-dependency serializations (read→write etc.) vs rejected conflicts under sequential mode (`--parallel=deterministic`), back-verified by the access/alias analyses.
- determinism: pure-associative reduce bit-identical across worker counts/grainsizes; relaxed-FP reduce reproducible only per fixed configuration (documented test).
- Executor/topology: `SystemTopology` reports deterministic per host; `--explain-parallel` dump stable.

## 9. Acceptance (DoD)

1. Design §64 invariants hold (verifier-checked where mechanically possible).
2. Multi-worker execution of a static-DAG program agrees with its `--parallel=deterministic` and one-worker runs on both backends (observably equivalent).
3. `reduce` (valid operator) deterministic across schedules/modes; trapping-`+` reduce rejected.
<a id="P47.9.4"></a>

4. GC safe under concurrency exhausted by the sherpa: no freed-live-object, corruption, or region-clobber regressions in the GC stress suite.
5. Failure aggregation canonical (§37/§38), `ParallelFailure<E>` contract holds; stats non-contractual.
6. `--explain-parallel`/`--parallel=deterministic` shipped; `Trace/replay` hooks stubbed (not required).
7. `await`-in-`parallel` and `concurrent`-in-`parallel` rejected; spawn resolution table (`concurrent`→async, `parallel`→CPU) enforced.
8. ECS/SIMD integration remains library-level: compiler exposes only generic analysis/thread/property metadata; no ECS-specific compiler branches.

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| GC/runtime is single-threaded today (documented Phase-18 freeze) | Stage gate: concurrent dispatch gated on TLS regions + per-thread roots + synchronized bookkeeping + STW handshake; sequential-equivalence mode ships first |
| Monolith IR surgeries (`Rvalue`/`Terminator` blast radius across ~10 crates) | prototype DAG as `analyses::mir_parallel` side-table over `Stmt`-level markers before `Terminator` surgery; split `hir`/`mir` lib.rs first |
| `FnEffects` too coarse today (`Vec<bool>` param lists, no `CallClosure/Virtual/Interface` handling) — DAG edges would be vacuous | Stage A upgrades effects to place-level summaries + conservative `Opaque*` folding; DAG legality only as strong as its summaries |
| Alias analysis conservative-legal but precision-limited (dynamic Index always-overlap) | documented conservative edge insertion; Phase-23 upgrades improve width automatically; no new unsoundness |
| Release/GC bookskeeping under growing concurrency | bonding: STW every collect, capability-tracked, stress suites |
| Work-stealing executor SLOC/complexity on Windows MSVC | start single-tenant pool; keep ABI between executor API slot and node closure stable |
| Determinism expectations overpromised | invariants 11/6–8 pin what is/isn't guaranteed; docs distinguish "deterministic in any mode" (associative reduce) vs "reproducible per config" (deterministic mode) |
| Scope creep (biggest phase ever) | increments A–J land behind independent gates; no construct reaches concurrent dispatch before its verification increments land |

## 11. Frozen decisions

Design §64 (1–47 items incl. 18a/18b/19a/19b) frozen verbatim, plus:
1. Stage gate: concurrent dispatch unlocked only by thread-safe runtime foundations (GC/regions per-thread); until then, sequential observable-equivalence mode only.
2. `@thread_bound` derives non-transferability/non-shareability; `ThreadTransferable`/`ThreadShareable` compiler-derived in v1.
3. `AsyncSpawn`/`ParallelSpawn` distinct from HIR onward; Respawn styles deferred.
4. Mandatory-safepoint cancellation model (§35.1 list exact); safepoint locations never include ordinary loop backedges.
5. `concurrent`-nesting ban, `await`-in-`parallel` ban, no unscoped `spawn`, lexical-only `join`, no detached tasks (v1).
6. `worker` semantics (`max participating slots`, not N thread creation), `require` semantics, `grainsize` hint semantics.
7. `ParallelFailure<E>` deterministic contract: primary+others, canonical order; counts migrate to diagnostics/stats (never in the error value).
8. Deterministic-mode reproducibility is per fixed configuration for non-associative reducers (f64/f32 `+`); not invariance across configs.
9. Executors/coreGroups/topology all runtime/library; compile-time target info stays separate.
10. ECS and communication primitives remain libraries; no per-algorithm compiler magic beyond the shared analyses.

## 12. Open decisions

- Async **lowering** choice (stackless state machine vs heap-backed coroutine frame) and internal frame pinning — implementation details this phase deliberately leaves open (§3 of design).
- Trace/replay implementation (`--parallel-trace/replay`) — future tooling.
- Nested executors with explicit override path; scheduler policy surface beyond work-stealing default.
- CoreGroup/Executor builder-API spellings (provisional; stable semantic operator set from §45). **Verified rev 42:** the design's example needs an *anonymous* record literal, which no phase specifies, and the *named* `StructLit` Phase 01/03 do specify **landed** (2026-09-30: the parser, resolver, checker and HIR implement it), so a named options struct is expressible today; the anonymous form the example uses is still unspecified, so resolving this decides a construction shape as well as names — see the I row.
- Relaxing `concurrent`-inside-`parallel` if suspension-aware scheduling lands (design §4.2); relaxing cycle-free static-DAG assumptions for dynamic graph rewrites.
- FP-reducer relaxed-reducer final syntax (deferred to the FP design, §22 of design).
- `ParallelExecutionStats` richer profiling fields (§36 of design).

---

## 13. Increment ledger (recorded 2026-09-25, T-G13; updated T-G13-INC)

> _Estado de implementação: ver [status](../status/phase-47.md#7-movido-da-spec)._

<a id="A.1"></a>
<a id="A.2"></a>
<a id="B.1"></a>
<a id="B.2"></a>
<a id="C.1"></a>
<a id="C.2a"></a>
<a id="C.2b"></a>
<a id="C.2c"></a>
<a id="D.1"></a>
<a id="D.2"></a>
<a id="D.3"></a>
<a id="D.4"></a>
<a id="E.1"></a>
<a id="E.2"></a>
<a id="E.3"></a>
<a id="F.1"></a>
<a id="F.2"></a>
<a id="F.3"></a>
<a id="F.4"></a>
<a id="F.5"></a>
<a id="G.1"></a>
<a id="G.2"></a>
<a id="H"></a>
<a id="I.1"></a>
<a id="I.2"></a>
<a id="I.3"></a>
<a id="I.4"></a>
<a id="J.1"></a>
<a id="J.2"></a>
<a id="J.3"></a>

| Incr. | Scope | Owner | Trigger | Status |
|---|---|---|---|---|
| A | `ThreadTransferable`/`ThreadShareable` derivation; data-race/effect summaries (`Opaque*` + `CancellationObservable`) | `ty`, `analyses` | Phase 23 queryable place-level `FnEffects` (G04, done) + Phase 35 property algebra | ver [status](../status/phase-47.md#7-movido-da-spec) |
| B | Executor + one-worker sequential dispatch correctness | `runtime`, `driver` | A + runtime gate (both met) | ver [status](../status/phase-47.md#7-movido-da-spec) |
| C | Parser/HIR/MIR for `parallel`, static DAG, canonical node IDs, `spawn` scope resolution | `parser`, `hir`, `mir` | A (met) | ver [status](../status/phase-47.md#7-movido-da-spec) |
| D | `parallel for` semantics, conflict rejection, chunking, consuming decomposition | `hir`, `mir`, `analyses`, `codegen-*` | C + Phase 28 consuming iterators (G06 remainder) | ver [status](../status/phase-47.md#7-movido-da-spec) |
| E | `let local`, `let reduce` (purity/associativity, trapping rejection) | `hir`, `ty`, `codegen-*` | C | ver [status](../status/phase-47.md#7-movido-da-spec) |
| F | `Atomic<T>`, `Shared`/`Mutex`/`RwLock`, `Channel`, GC-safe atomic backing | `runtime`, library, `ty` | E | ver [status](../status/phase-47.md#7-movido-da-spec) |
| G | `spawn` both forms, `join;` lexical phase boundary, `Barrier` integration | `hir`, `mir` | D | ver [status](../status/phase-47.md#7-movido-da-spec) |
| H | `ParallelFailure<E>` canonical aggregation, safepoint insertion, cancellation drop glue | `mir`, `codegen-*` | D, G | H0 landed (rev 63); H1 landed (rev 65: expression form, residual rewrite, `std.parallel` aggregation); H2a landed (rev 66: region form, fail-fast); H3a landed (rev 67: checkpoint in a pooled body); H4 landed (rev 68: verifiers E4716 and E4712); H2-H4 not started |
| I | `on`/`workers`/`require`, `SystemTopology`/`CoreGroup`, `concurrent`/`await` integration | `runtime`, `driver` | H | ver [status](../status/phase-47.md#7-movido-da-spec) |
| J | `--explain-parallel`, `--parallel=deterministic`, DAG dump | `driver` | I | ver [status](../status/phase-47.md#7-movido-da-spec) |

**Increment A sub-deferrals (owner / trigger):**

- `CancellationObservable` producer: the effect *flag* and its transitive
  union/classification landed in A.2, but the only producer,
  `cancellation.check()`, is increment H (safepoint insertion). Owner `mir`,
  trigger H.
- `@thread_bound` on `enum`/`distinct`: **landed (rev 7).** `type_attrs` records
  structural type attributes for every nominal declaration, so the derivation
  (which already consulted `enum`/`class`/`distinct` defs) finally sees them, and
  `@reflect`/`@type_guid`/`@fixed_address` on those kinds register instead of being
  silently ignored. **`class` remains open:** a `ClassDecl` carries no `attributes`
  field in the AST at all — its own Phase 25/36 surface gap. Owner `ty`.
- `Opaque*` precision: every unknown callee folds all three opaque effects
  conservatively; refining this against the FFI/raw boundary's declared summary
  is Phase 49 work. Owner `analyses`, trigger Phase 49.
- Thread properties are compile-time only and carry no runtime `TypeInfo` bit
  this revision (design §28: compiler properties, not user interfaces in v1).
  Owner `ty`, trigger increment C / increment J if a runtime-visible flag is
  needed.

Runtime deferrals carried from phase-18 rev 5 remain: precise stack maps and
register spilling are out of scope, so a root that lives only in a register (not
in memory) at a safepoint is still not traced; a mutator must reach an
allocation safepoint for a collection to complete, and a thread that blocks
without a safepoint must unregister first.

> _Estado de implementação: ver [status](../status/phase-47.md#7-movido-da-spec)._

## 15. Cold tasks and real suspension (rev 81)

The owner-approved contract in `docs/design/async-suspension-design.md` revision2 is adopted for increment I. Its Source contract, Required static effects, Structured execution, Arguments/borrowed values/results, State/initialization/Drop and Managed roots/no-GC sections are normative. Implementation representation and evidence sections are informative.

1. An `async function f(...): T` call evaluates arguments once and constructs an owned, non-Copyable, thread-bound `core.task.Task<T>`; it does not execute f's body. The logical body result is T and the callable result is Task<T>.
2. Await of Task<T> consumes it and yields T once. Pending child execution suspends its async parent, preserving stable frame storage, live values and initialized/moved/drop state. Await of an immediate value is identity; generic await-result projections resolve after substitution.
3. Await in ordinary functions drives the same cooperative executor synchronously. Nested driving never reenters a running task. Existing lexical E4704/E4705/E4706 restrictions remain, together with the transitive MaySuspend/OpaqueIO CPU-work prohibition of DESIGN-3.10/3.11.
4. `concurrent` enqueues and owns spawned children and joins them before any normal/early scope exit releases their captures. No child is detached. CPU spawn and its thread-property checks are unchanged.
5. `core.task.yield_now(): Task<void>` is cold and, when awaited, offers an already-ready sibling a turn. It does not create a thread, timer or I/O operation. No other external pending source is exposed in this increment.
6. Task captures preserve read/write/move intent. Borrowed owners cannot be destroyed, moved or incompatibly accessed while the task can use them. Returned external views retain their loans; results cannot point into a frame that await destroys.
7. Dropping an unstarted task releases owned captures without running its body. Suspended destruction drops exactly initialized, still-owned values. Completed unconsumed output is dropped; consumed output is not dropped again. Root registration remains live through cleanup and is removed before freeing frame storage.
8. Frames remain traceable across suspension in GC builds and are balanced owned allocations in no-GC builds. Implicit frame allocation uses the existing implicit-allocation OOM termination policy. This never legalizes unsupported traced storage under no-GC.
9. Suspension/I/O summaries are canonical per monomorphized callable, including helper/closure/dynamic calls. Task construction does not inherit execution of its cold body. Dynamic interfaces use explicit conservative ceilings; concrete implementations cannot exceed them. Runtime backend selection cannot erase the OS-I/O MaySuspend/OpaqueIO contract.
10. No reactor/nonblocking sockets, detached tasks, async thread migration, foreign async ABI or H3b-wide cancellation is included. The C backend remains frozen and must explicitly refuse unsupported async lowering.


### 15.1 Explicit callable effect ceilings (revision 82)

`@effect_ceiling(call, latent?)` takes one or two string literals. Each is `"none"`, `"may_suspend"`, `"opaque_io"`, or `"may_suspend,opaque_io"`. The first bounds effects while calling the callable; the optional second bounds execution of its returned cold task and defaults to `"none"`. These are upper bounds, not a promise that the callable actually performs an effect. A body is checked against its declaration; a dynamic slot's ceiling bounds all implementations and is used by dynamic calls. Interface/virtual slots require explicit ceilings; unknown foreign/native targets remain conservative unless declared. E4720 reports forbidden inferred effects in CPU work, E4721 a missing dynamic ceiling, E4722 a malformed or exceeded ceiling. Invalid attributes are rejected; no unrecognized ceiling may become an empty effect set.

### 15.2 Output access in task identity (revision 83)

The owner-approved output-access resolution in `docs/design/async-output-access-and-allocator-effects.md` is normative. `Task<T>` yields an owned T; `Task<write T>` yields an external writable place with pointer representation and the ordinary return-place proof. Output access is part of canonical type identity and survives moves, wrappers, interface results and generic substitution. Await preserves the category and external-owner loans. Existing read-view output ownership contracts remain intact. A task may not yield a place or view into frame storage destroyed by completion/await. Construction, suspension and cleanup do not strengthen borrowed authority.


### 15.3 External event suspension (revision84)

Adopt docs/design/net-async-events-design.md revision1 sections3-5. Pending distinguishes runnable yield from externally blocked work. A blocked task is not requeued until readiness, stop or deadline; dependency wakes propagate to its awaiting parent without reentering a running task. Harvest events/deadlines on scheduler turns, and block the driver on OS readiness only when no runnable task remains. Registration/recheck prevents lost wakeups; generation/lifetime validation prevents stale wakes. Native notifications never execute user code or retain managed byte pointers. Drop disarms/drains registrations before captures/frame storage are released. Existing Task identity, cold construction, access-preserving outputs, structured joins, effects and GC/no-GC ownership remain binding. Native internal leaves do not expose a public Future/poll or foreign Task ABI. Implementation/acceptance in progress; phase remains Partial.
