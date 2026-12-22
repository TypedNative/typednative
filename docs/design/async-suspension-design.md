# Async suspension and cold tasks

Revision: 2 (2026-12-03). Status: approved by the owner on 2026-12-03; implementation in progress.

Adopted supplements: Phase47 revisions82/83 define explicit callable ceilings and access-preserving Task outputs; Phase50 revision118 constrains allocator execution. The owner-approved supplemental contract is [async output access and allocator effects](async-output-access-and-allocator-effects.md).

## Intent and evidence

Implement actual suspension/resumption for Phase47 increment I before building evented std.net. Preserve structured lifetimes, ownership, deterministic cleanup and GC/no-GC support. Async remains cooperative and does not create OS threads.

Today `FnDecl.is_async` is parsed, but callable types return the ordinary result type; `ty/check/expr.rs` gives await the operand type; `hir/lower.rs` replaces Await with its operand; `mir/lower.rs` executes Concurrent and Spawn inline. A baseline program increments a global from an async function, stores its call result, then awaits it. It prints `1,42,1`. The chosen cold-task contract requires `0,42,1`.

Sources: docs/plans/phase-47-async-parallel.md sections1/2/4/6/13; docs/design/typednative_async_parallel_final_design.txt sections3/4/27; Phase09/23/28 ownership, aliases and Drop; Phase20 no-GC; Phase40 internal stable addresses; DESIGN-3.10/3.11 and Phase51 section2.3 static suspension/I/O effects. Existing inline scheduling is explicitly a partial implementation, not proof of working coroutines.

## Owner decision and approaches

The owner selected: **calling an async function creates a task; await/spawn execute it**. Starting the body at the call and running until its first suspension was the alternative; it is not the selected behavior.

Implementation proposal: explicit compiler-owned stackless state machines over MIR and a single-thread cooperative executor. This fits MIR's canonical ownership/drop facts and the existing LLVM target policy. Stackful OS fibers/contexts would introduce separate stacks and register/root-scanning obligations and a larger per-task footprint. LLVM coroutine intrinsics are an alternative backend mechanism, but they must not become the language/runtime ABI: LLVM documents release-compatibility limits at https://llvm.org/docs/Coroutines.html. The representation remains a builder decision if all acceptance requirements below hold; explicit MIR states are recommended.

## Scope

Deliver cold tasks, retained suspension nodes, real task frames, await, structured async spawn/join, cooperative yield, cleanup, borrowed arguments, managed roots and the statically inferred suspension/I/O effects required by DESIGN-3.10/3.11. Windows and Linux, LLVM, O0/O2, GC/no-GC are required.

This change does not add an I/O reactor or make existing blocking std.net calls nonblocking. It does not add detached tasks, work stealing for async tasks, thread migration, async FFI, public user-defined Future/poll implementations, or CPU-preemptive cancellation. These are separate contracts; std.net events follow this implementation.

## Source contract

Proposed library module/type names are **new**, not existing symbols:

- `core.task.Task<T>` is the owned result of calling `async function f(...): T`. The declaration's T remains the body's return type. Call expression/function-signature result is Task<T>.
- Argument expressions are evaluated once at the call, in existing evaluation order. Captures are prepared then; the async body performs no work until driven by await/spawn.
- Task<T> is move-only, NeedsDrop, and thread-bound in this version. Moving the handle does not relocate its frame.
- `await task` consumes a Task<T> and produces T exactly once. Await of an immediate value remains an identity operation, preserving the existing ready-value behavior and allowing shared generic logic. Existing owner diagnostics reject a second await/use of a consumed task. The compiler must represent a generic await-result projection until substitution can distinguish Task<T> from a ready value; it must not guess the result type before specialization.
- Await inside an async body is a real suspension point: if its child is pending, the enclosing frame is saved and its poll returns to the executor. It must not recursively block until the child finishes.
- Await of an already-complete child can continue without yielding. Await is not a promise to create a thread or change cores.
- Existing synchronous `main` may await. An await in an ordinary function is a synchronous driving boundary using the same executor; it blocks that caller until completion. Nested driving must never poll a currently-running task again or create a private worker pool. Such a function is not converted into a resumable async function.
- Lexical E4706/E4705/E4704 restrictions remain: no direct await in CPU parallel, no concurrent inside parallel, no unscoped spawn. In addition, the inferred-effect check rejects transitively suspending or opaque-I/O calls in CPU parallel work, including calls hidden by helpers, closures, interfaces and generic substitution.
- Ordinary source exports can expose Task<T>; foreign C/native/public ABI declarations cannot expose an async callable or Task representation. Explicit diagnostics are required rather than ABI miscompilation.

## Suspension primitive

`core.task.yield_now(): Task<void>` constructs a cold task. Awaiting it offers another already-ready sibling an opportunity to run before the yielding task resumes; with no sibling it still completes normally. This is the first explicit pending source and the test of real interleaving. It carries no timer, I/O, thread or external wake registration.

The first scheduler can treat pending as runnable-on-a-later-turn because the only leaf pending source is cooperative yield. It must not claim support for sleeping/I/O futures. An event reactor will require a specified wake/wait protocol before adding such pending sources; it must not be implemented as a busy polling loop around blocking sockets.

## Required static effects and generic code

DESIGN-3.10/3.11 and Phase51 section2.3 already require this; it cannot be deferred while claiming this increment correct. Keep one canonical effect summary per instantiated callable, separate from the source marker and callable return type. Do not union different generic instances into one DefId summary and then reject a known-safe instance because another instance can suspend.

Calling a cold-task factory does not execute its body: construction effects and latent execution effects must remain separate. Awaiting/driving a task observes its execution effects. Generic algorithms use the same source body for immediate and suspending concrete operations; the compiler specializes await-result typing and the effect summary without requiring paired fn/async-fn variants. Ordinary generic helpers can synchronously drive an awaited value; that remains one API, and the driving effect is visible to all callers.

A synchronous helper containing await of a possibly-pending task is transitively MaySuspend. `parallel { helper(); }` must be rejected when that is the helper's inferred effect, even though the parallel block has no await token. The matching immediate-only generic specialization may remain usable in CPU work if its inferred effects are clear. Dynamic calls use the explicit conservative interface ceiling; unknown/external targets cannot be assumed non-suspending/non-I/O. Source declaration ceilings will be formalized in the phase amendment before implementation, following the repository's snake_case attribute convention. Concrete implementations cannot exceed an applicable declared ceiling.

OS-backed I/O retains both MaySuspend and OpaqueIO in its static contract even while this gate still uses the blocking backend. Backend readiness or a fast successful call cannot erase those effects. Merely marking every async-related call opaque or banning all generic helpers is not an implementation of the required specialization rule.

Task-returning functions are cold factories; normal functions with a synchronous await driving boundary retain their logical result API and publish the driving effect. This does not promise transparent asynchronous OS I/O yet. Actual suspend/resume representation belongs to compiler frames; changing backend timing must not change borrow legality or static effects.

## Structured execution

`concurrent` owns its child tasks and cannot complete until they finish. Async `spawn` enqueues work rather than executing the body inline. Both `spawn f()` and `spawn { ... }` remain supported: a call to an async function contributes its Task; an ordinary expression/block is outlined as a child task. Async task captures need not be ThreadTransferable because execution stays on one thread. CPU-parallel spawn keeps its existing semantics and thread-property checks.

The parent continues until it awaits, reaches its join, or otherwise drives the executor. The executor must provide progress to ready siblings and prohibit reentrant polling of the current task. Nested scopes reuse the executor but have distinct child ownership. Early scope exits drain/join admitted children before dropping captures/parent locals, under the existing structured-lifetime rule. No child becomes detached by losing a source handle.

No general task-start/completion order beyond the documented yield/await and join constraints is promised. Tests assert those constraints, not incidental queue ordering.

## Arguments, borrowed values and results

Owned/move arguments transfer into the task at creation and release exactly once if it is never started. Read parameters keep existing value/borrow intent: scalar/value copies remain values; views preserve their referent loans and noncopyable borrowed objects remain borrowed. Write arguments are exclusive borrowed places, not snapshots. No borrowed input may be moved, dropped or incompatibly aliased while a pending task can use it.

A task must not escape a borrowed owner. Task moves, aggregate wrapping, generic calls and field projections preserve those loans. Creating two tasks that hold overlapping write borrows is rejected even on the single-thread executor. Async does not weaken alias permissions.

On await completion, consumed-input loans can end, while a view returned as T retains the original external-owner loans required by the async body's return summary. A returned view into the task's own soon-to-be-destroyed frame is rejected. Existing disjoint-field precision must be preserved where the ownership analyses already establish it.

## State, initialization and Drop

Each frame has a stable address, resume/destroy callbacks, a program counter and storage for values live across suspension. Captured references and addresses of frame locals must not point to a prior stack activation. The compiler can initially spill all MIR locals, but it must retain initialized/moved/drop flags and correct target alignment.

Lifecycle: Created -> Running -> Suspended -> Running -> Completed -> Consumed/Destroyed. Destruction is legal only when not being polled. It is impossible for safe source code to poll a destroyed/completed task, extract a result twice, or invoke its destructor twice.

Dropping an unstarted task drops owned captures without running its body. Dropping a suspended unspawned task cancels at that suspension boundary and runs cleanup for exactly the initialized, still-owned values. Values not yet initialized or already moved/dropped are skipped. Ordinary source Drop code remains synchronous; cleanup must preserve reverse lexical ownership order and existing partial-move rules.

A completed unconsumed result is dropped. An awaited result is moved out before destruction and is not dropped twice. Scope-owned spawned tasks remain scope-owned until joined, including when source control leaves early. Frame destruction cannot free storage still referenced by a parent/child task or result view.

No new preemptive/global cancellation behavior is added to `cancellation.check()`; Phase47 H3b remains separate. Current abort/panic behavior stays terminating, without a new unwind promise. Implicit frame allocation follows existing implicit-allocation OOM termination policy; no invalid placeholder task is returned.

## Managed roots and no-GC

Suspended frames must be collector roots even though their values are off the active stack. Reuse the collector's canonical tracing machinery for managed references and expose an owned frame-root registration lifecycle; a raw pointer to malloc memory is not sufficient.

Publish zeroed/initialized frame storage before a safepoint can collect its captures. Keep root registration live while destroy callbacks/user Drop code can collect; remove it only after cleanup and before freeing the frame. Registration/removal/scanning must synchronize with the existing stop-the-world/root protocol. Do not hold a root-list lock while executing user Drop.

No-GC frames/queues are owned allocations with matching release and explicit checked sizes/alignment. They cannot call the collector or convert unsupported Traced storage into apparently-owned storage. Existing E2004/E2005 and loan guards remain enforced; no-GC allocation-balance tests must cover unstarted, suspended, completed and consumed tasks.

## Compiler/runtime boundaries

- Type checking distinguishes logical async output from callable Task result and preserves generic substitutions, method signatures and parameter access. Retain async identity canonically in type tables; do not infer it later from names.
- HIR retains async functions, Await and resolved async Spawn. HIR escape/capture walks must cover the retained nodes.
- MIR represents task construction, suspend/resume and destruction edges. Reuse canonical locals, initialized/moved state, access roots, return-loan summaries and Drop elaboration; do not invent a backend-only ownership model.
- Async frame lowering supplies typed callbacks and a result slot to a small cooperative runtime. `await`/join drive that runtime; callbacks cannot poll a running or completed frame.
- Runtime owns queue/scope bookkeeping and frame/root lifetime, not source type semantics or implicit threads. A scheduling/root implementation must fail explicitly on invalid state and allocation failure.
- LLVM is the implementation/gate backend. Keep codegen-c building; unsupported new async lowering on frozen C must produce the existing explicit backend-refusal mechanism, not a silent inline fallback.

## Acceptance tests

1. Cold construction prints0/42/1 rather than baseline1/42/1. Unstarted bodies have no side effects; argument effects occur once at construction.
2. Nested async calls, locals before/after two or more awaits, loops/branches/match/early returns, generic and method calls resume correctly in O0/O2.
3. Two scoped tasks using yield_now interleave and finish before scope exit; ordinary spawned blocks/calls still work; nested joins and synchronous await driving never reenter a running frame.
4. Duplicate await/use is rejected. Ready-value await stays an identity; generic await-result projections resolve correctly after substitution. Forbidden parallel nesting/await and unsupported foreign async signatures have stable diagnostics. Pair a safe immediate-only generic helper with a suspending/opaque-I/O specialization: only the latter is rejected in CPU work. Cover direct, indirect and interface paths and cold creation versus actual execution effects.
5. Exact Drop counters cover owned captures before start, values initialized before/after each suspension, partial moves, early returns, result extraction and abandoning a suspended task. Suspended-frame cancellation that is unreachable through safe source in this first API is tested through the internal compiler/runtime harness; no new public poll/cancel API is implied. A Drop callback triggering GC must not lose another live capture.
6. Borrowed inputs survive Task moves, wrappers and generic calls; moving their owner too early is rejected. Returned borrowed views stay tied to external owners and cannot reference destroyed frame locals.
7. Force collection while the only references to managed data are in suspended tasks/results. Resume and verify exact data; repeat during sibling completion/destruction.
8. No-GC allocation balance and no-collector IR checks cover successful, unstarted and suspended destruction. Erased/owning codec values across awaits retain current ownership guarantees.
9. Deep/nested driving, empty scopes, repeated scopes and many sibling yields must make progress without OS-thread growth or busy-spin I/O behavior. Frame storage/layout respects actual sizes and alignments.
10. Repeat on Windows/Linux with GC/no-GC and O0/O2. Existing corpus, ledger, applicable ENG5 gates and ENG5.2 benchmark baseline comparison remain required; keep failures and retries in evidence.

## Normative adoption and delivery

Before product implementation, record the new cold-task/call/await/lifetime rules in Phase47 CHANGELOG, bump the actual latest revision, update its implementation banner and synchronized README/IMPLEMENTATION_PLAN rows. Keep Phase47 Partial until the whole phase is done; do not mark H3b, evented std.net or unrelated increments implemented. Update old inline-status prose as historical evidence.

Preserve concurrent filesystem/AsPath and BOUND-INT-LITERAL-UNCHECKED edits. Current implementation baseline is immutable4f6e1677, with separate build/evidence under target/async-await. The owner approved implementation, Windows/Linux O0/O2 GC/no-GC validation, ledger replay and a final commit. Preserve other sessions' work. The implementation baseline advances to 7678a1fa after the independent AsPath commit; the prior4f6e1677 baseline remains historical evidence.

## Builder review

An independent builder review found one required scope issue: the first draft retained only lexical parallel restrictions and did not reconcile generic suspension inference. Revision2 includes those existing DESIGN-3.10/3.11 and Phase51 section2.3 obligations in this increment; it does not defer them. It also preserves await of immediate values and requires a substituted await-result projection, so generic source does not have to duplicate synchronous/asynchronous logic. These are source-driven requirements, not additional owner decisions. The remaining implementation choices stay with the builder.
