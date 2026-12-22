# Phase 47 increment H: failure aggregation and cancellation

Status: **D1, D2 and D8 decided by the owner on 2026-11-26 (following the recommendations of the prior-art study); D3-D7 still recommendations** · non-normative · nothing below is implemented
Prior-art study: `reports/Falha em regiões paralelas.md` (six surveys; the report and `research_notes/` are git-ignored)
Specification: [`phase-47-async-parallel.md`](../plans/phase-47-async-parallel.md) rev 62 (**frozen**; it wins on every rule), §6.9, §6.11, §7 (E4710, E4711, E4712, E4716), §11 increment H
Design source: `typednative_async_parallel_final_design.txt` §34-§39, §52, §53
Related: Phase 28 (ownership, consuming iterators), Phase 16 (drops), `crates/runtime-c/src/lib.rs` (`tn_parallel_*`), `crates/mir/src/data.rs` (`Stmt::CancelCheck`, `Stmt::ParallelNode`), audit rows P47.6.9, P47.6.11, P47.6.14

## 1. What the specification already fixes

1. **Result model (§39).** A failing parallel expression is an ordinary `Result<T, ParallelFailure<E>>`; recoverable failure is `Result`, `panic` stays abort. No exception-style aggregate.
2. **Aggregation (§36-§38).** `ParallelFailure<E> { primary: NodeFailure<E>, others: Vec<NodeFailure<E>> }`, `NodeFailure<E> { node, error }`. Ordering is the canonical DAG order (`N0`, `N1`, `N2.N0`, source order as tie-break) and, for `parallel for`, the **logical iteration index**; never completion time. Cancelled/skipped counts are *not* part of the struct (`ParallelExecutionStats`, no determinism promise).
3. **Node states (§34, §53).** `Failed` on `Err`; unstarted dependents `SkippedDependency`; unstarted independents `Cancelled`; running independents `CancelRequested`, which may still end `Succeeded`.
4. **Cancellation is cooperative (§35).** Observed only at mandatory safepoints (node schedule start; `parallel for` chunk start/end; blocking channel/`Barrier` operations; dynamic dequeue) and at explicit `cancellation.check()`. Never per loop back-edge, never preemptive. Drop glue of every live value runs at the observing safepoint. Cancellation is not rollback.
5. **Verifier (§52 and E4712/E4716).** Missing drop on cancellation, successor-before-predecessor, dependent-after-failed-prerequisite and incorrect aggregation are verifier violations.
6. **P0 gate.** One worker, a sequential topological schedule and `--parallel=deterministic` must be observably equal to the parallel run (spec §10).

## 2. What exists today (measured 2026-11-26)

| Piece | State |
|---|---|
| `Stmt::CancelCheck` | Exists in MIR, produced by `cancellation.check()`. Both backends lower it to **nothing** (`codegen-llvm/src/body.rs:870`, `codegen-c/src/body.rs:753`). Its only effect is the `CancellationObservable` flag in `analyses/src/alias.rs`. |
| Runtime | `tn_parallel_for(count, grainsize, closure)` and region frames. No failure slot, no cancel flag, no safepoint call. |
| `ParallelFailure<E>`, `NodeFailure<E>` | Not declared anywhere in the standard library. |
| E4710, E4711, E4712, E4716 | No emitter. |
| Failure inside a body | **Unspecified and broken.** `return Err(i)` inside a `parallel for` body type-checks and then fails at codegen with `E9003 return operand does not match the declared unit return type` (the body is outlined as a unit function). A bare `return;` in the body is accepted and behaves as `continue` for that iteration (the program printed `0 1 3 99`), which is neither a function return nor a documented rule. |

The last row matters: it is what H must replace, and it is a defect independent of the rest (see §7).

## 3. Decisions the owner must take

Each has a recommendation; none is implemented.

### D1. How does a body report failure? — **DECIDED: option A**

The spec says `Result<T, ParallelFailure<E>>` but does not fix the **source form**. Options:

- **A (recommended).** A `parallel for` / `parallel` region used in a function returning `Result<_, ParallelFailure<E>>` treats `try expr else { ... }` inside a body as *this node/iteration fails with E*. The region as a whole is an expression of type `Result<void, ParallelFailure<E>>`, written `let r = parallel for ...;` or propagated with `try`. A bare `return` in a body is **E4716-class refusal** (a body is not the function).
- **B.** Keep the region a statement and add a distinct keyword (`fail err;`). Smaller grammar risk, but a new keyword for a rule the spec already expresses through `Result`.
- **C.** Only `parallel for` bodies returning `Result<void, E>` through a closure-like form. Rejects the DAG region.

**Decision (2026-11-26): A.** `try ... else` marks the iteration/node failed; the region is an expression of type `Result<void, ParallelFailure<E>>`; a bare `return` and `break` in a body are rejected; `continue` stays (Chapel precedent; Cilk rejects `return`/`break` too). The region attaches the failing index/node id itself. B (`fail err;`) is the fallback if `try` cannot take a context-dependent meaning; C is rejected (it keeps `return` meaning "leave this iteration", the origin of A47-14). Open detail for the spec revision: the content of the `else` block and the treatment of `break`/`continue` inside it.

Recommendation A: it reuses the existing `try ... else` and the recorded `Result` model, and it removes the current silent `continue` behaviour.

### D2. The element of `E` across nodes — **DECIDED: one explicit `E` per region**

All nodes of one region must share one error type `E` (the region's `E`); no implicit union. Heterogeneous errors are the user's `map_error` to a common enum before the failure leaves the body. **Decision (2026-11-26): required**, because `ParallelFailure<E>` has a single `E` in the spec; prior art converges (rayon, tokio `try_join!`, Swift SE-0413, ZIO). The cost is `map_error` boilerplate in DAG regions with heterogeneous nodes; reopen only if implicit `From`-style conversion or first-class error unions are added to the language.

### D3. Where does the failure slot live, and when is it read?

Per region: an array indexed by canonical node id / iteration index holding `Option<E>`, plus one atomic `cancel_requested` flag in the region frame. The aggregate is built **once, at the join**, by scanning the slots in index order, so aggregation is deterministic by construction and no completion-time ordering exists to leak. Recommendation: this, with the slot array allocated by the region (GC-visible when `E` holds references; `E` must be `ThreadTransferable`, which E4702 already checks).

### D4. Safepoint insertion

Mandatory safepoints become a runtime call `tn_cancel_poll()` at the five places of §35.1. `Stmt::CancelCheck` lowers to the same call followed by a branch to the cleanup block. Recommendation: the *runtime* owns the flag test (a relaxed atomic load), the compiler only places calls; chunk boundaries live in `tn_parallel_for`, so `parallel for` needs no per-body insertion.

### D5. Cancellation drop glue (E4712)

At an observing safepoint the node must drop every live owned value exactly once and mark itself `Cancelled`. The compiler already knows the live set (`mir_drops` obligations) and has the drop-flag machinery of Phase 16 (A16-14/A16-16). Recommendation: lower each safepoint as an **early exit edge** to a per-body cancellation block that runs the same elaborated drops a `return` would, then returns a `Cancelled` marker to the runtime. This reuses the verified exactly-once logic instead of a second one. E4712 then means "a safepoint with no cleanup edge" and is a verifier backstop, not a user-facing rule.

### D6. Consuming `parallel for` and E4710

`parallel for x of move xs` already drops each element once on normal completion (verified). Under cancellation the *unstarted* elements must still be dropped by the join. E4710 (duplicate or unprovable ownership) has no reachable form with built-in arrays today (§2); recommendation: keep it reserved and implement the unstarted-element drop in the join, not a new diagnostic, until a collection with non-trivial decomposition exists.

### D8. Which failures does `others` contain under cancellation? — **DECIDED: best effort, ordered, outside the P0 equality**

The study found that no runtime selects the reported error by canonical index (Java, Go, rayon, Kotlin, Swift and asyncio choose by arrival time); the index-ordered precedents are Elixir `async_stream` (input order), C# `Break` (lower indices still run) and rayon `find_first`. Ordering the failures that were *observed* by index is trivial and deterministic. **Membership is not**: under fail-fast cancellation with one worker the loop never reaches iterations 19 and 42 after 15 fails, so the H1 test "failures at 15, 19, 42 aggregate identically at 1, 2 and 8 workers" cannot hold.

Decision, in line with spec section 34 (unstarted independents are `Cancelled`):

1. `primary` is the lowest-indexed observed failure, with the **prefix rule**: after a failure at index *i*, iterations with a smaller index still run to completion; only unstarted higher ones are skipped. This makes `primary` identical at any worker count.
2. `others` is the observed failures sorted by canonical index; its **membership is best effort** and is outside the P0 equality. The equality holds for `primary` and, in `--parallel=deterministic`, for the whole aggregate.
3. A failure caused by the cancellation itself is never recorded (asyncio and Trio do the same).
4. Spec section 36 ("all observed failures are retained") already says this; the revision should state it explicitly and name the prefix rule.

The H1 gate becomes: failures at 15, 19, 42 give `primary = 15` at every worker count, `others` sorted and a subset of `{19, 42}`, and the full `{19, 42}` under `--parallel=deterministic`.

### D7. Is `ParallelExecutionStats` exposed?

Spec says diagnostics only. Recommendation: not in v1 (no public surface); expose through `--explain-parallel` output only.

## 4. Proposed slicing

| Slice | Content | Gate |
|---|---|---|
| H0 | **Fix the current defect:** `return` in a parallel body is a diagnostic (the E4716-family code, assigned by the spec revision), never a silent `continue` and never an `E9003`. Independent of D1-D7. | fixtures for `return;` and `return value;`; one-worker differential |
| H1 (**specified in Phase 47 rev 64, not implemented**) | `ParallelFailure<E>`/`NodeFailure<E>` library types, the per-region slot array, aggregation at join in canonical order, D1 option A for `parallel for` only, the D8 prefix rule. | failures at 15, 19, 42: `primary = 15` for `TN_PARALLEL_WORKERS` 1..8, `others` sorted and a subset of `{19, 42}`, the full set under `--parallel=deterministic` |
| H2 | Region form: DAG nodes, `SkippedDependency`, `Cancelled`, canonical ids (`N2.N0`). | DAG failure ordering fixture; `--explain-parallel` shows states |
| H3 | `tn_cancel_poll`, the five mandatory safepoints, `cancellation.check()` lowering, cancellation cleanup edges with exactly-once drops; E4712 verifier backstop. | drop-count fixture under forced cancellation; negative control removing the cleanup edge |
| H4 | Verifier: E4716 for the §52 ordering violations; close P47.6.14. | verifier unit tests built from hand-written MIR |

H0 landed in Phase 47 rev 63 (E4719), extended in rev 64 to the residual `try ... else return`, which was found to swallow the error silently (A47-17). Each slice is a spec change where it adds a rule (CHANGELOG first, Phase 47 revision bump, banner, README/IMPLEMENTATION_PLAN/status sync), except H0 when it only assigns an existing reserved code.

## 5. Risks

- **Two backends.** The C backend is frozen (ENG-5.3); H is LLVM-only and the C backend answers with the existing E9003 refusal.
- **Interaction with `--no-gc`.** The slot array and the failure values need a release point; the level-1 rules (Phase 20) apply. Recommendation: the join frees the slot array, and a failing run under `--no-gc` is covered by a fixture.
- **Determinism.** The aggregate must not depend on which worker saw the failure first; D3 makes that structural, and the one-worker differential is the test.
- **Cost on the hot path.** Safepoints only at chunk boundaries and node starts keep the fast path at one relaxed load per chunk; measure on the ECS benchmark before and after H3.

## 6. Tests to write first

1. `parallel for` with failures at 15, 19, 42: `primary = 15` at 1, 2 and 8 workers, `others` sorted (D8), complete under `--parallel=deterministic`.
2. A failing node that has a running independent sibling: the sibling either completes (`Succeeded`) or is `Cancelled` at a safepoint; in both cases its owned locals drop exactly once.
3. `cancellation.check()` in a tight loop observes a failure raised by another node.
4. A dependent of a failed node never starts (`SkippedDependency`); its captured values are dropped by the region.
5. `--parallel=deterministic` and `TN_PARALLEL_WORKERS=1` produce the same aggregate.
6. Negative controls: no cleanup edge (a leaked drop), and aggregation in completion order (an unstable order).

## 7. Side finding to register separately

`return value;` inside a `parallel for` body is accepted by `tn check` and fails in codegen with E9003, and a bare `return;` silently acts as `continue`. This is a gap on its own (probe: a `parallel for` whose body returns, printed `0 1 3 99` with `TN_PARALLEL_WORKERS=1`). It is slice H0 above; it can be fixed before the rest of H is decided.

## 8. What is needed from the owner

Decided: D1, D2, D8. Still needed: confirmation of D3-D7 as recommended, and whether H0 may land before the spec revision of the rest.

## 9. H2 - the region form (`parallel { ... }`), measured state and open decisions (2026-11-26)

**Measured.** A `parallel { ... }` region has no executor behind it: its nodes are MIR markers (`ParallelNode`), the statements run in source order on the calling thread, and `--explain-parallel` shows only static structure (`nodes`, `edges`, `width`). The DAG is also weak where H2 needs it: a region whose node N0 writes a local and whose N1 reads it reports `edges: 0` (probed), so *which nodes depend on a failed node* cannot be derived from the current analysis. The terminal states `Failed`/`Cancelled`/`SkippedDependency` therefore exist only in the spec text.

**What H2 can deliver today** (the sequential schedule is the legal one): the region as an expression `Result<void, ParallelFailure<E>>`, a node-level `try e else return` meaning "this node fails with that error", canonical node ids in `NodeFailure` (`N0`, `N1`; the nested spelling `N2.N0` needs the id type extended), and a fail-fast rule after the first failure.

### D9. What a failure skips in a region - **DECIDED: A (2026-11-26)**

- **A (recommended).** Fail-fast with the prefix rule of D8: after the first failing node every later node is not started (`Cancelled`; `SkippedDependency` is reserved until the DAG has data-flow edges). `others` is empty in the sequential schedule and the aggregate is deterministic. No dependence analysis is needed.
- **B.** Run independent nodes to completion and skip only dependents (`SkippedDependency`). Gives a complete `others`, but needs trustworthy dependency edges, which the measurement above says do not exist for locals; wrongly running a dependent would read a variable its failed producer never initialized.

### D10. Node boundary of a failure

A residual ends the *node* (one top-level statement of the region), not the region: its remaining effects do not run, live owned values of that node drop once (the same exits a `return` uses), and a binding the node declares is uninitialized afterwards. Under A every later node is skipped, so no node reads it; the initialization analysis must accept that (a skipped node is control flow the checker has not seen, so the lowering has to make the skip explicit, as a guard around each later node).

### Slicing of H2

H2a: grammar and aggregation for the region (D9 A, ids `N<k>`), mirroring H1. H2b: nested ids (`N2.N0`) and `SkippedDependency`, after the DAG has data-flow edges (a separate gap to register: the `edges: 0` case). The first needs the answer to D9.
