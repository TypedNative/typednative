# Phase 18 — GC (Non-moving)

> **Revision:** 11 · **Spec:** frozen
> **Implementation status:** Partial (rev 10: the allocation counters of section 14 are implemented) — detalhes e histórico: [`docs/status/phase-18.md`](../status/phase-18.md)

<!-- revision-notes -->
<details><summary>Notas de revisão (histórico; podem conter regras normativas — texto original preservado, ver também o status file §8)</summary>

> **Revision:** 11 (frozen) - rev 11 (2026-11-20, spec change; **implemented**): section 14 makes the counter readers public (`core.mem.alloc_count`/`free_count`, Phase 50 section 4.1.2) and states the
> selection rule as built: the counting runtime is linked when a source outside the standard library names a counter
> reader, `assert_no_leak` or `bench(`; every other build keeps its allocation entry points and links constant-zero readers.
>
> **Revision:** 10 (frozen) - rev 10 (2026-11-20, spec change; **specified, not implemented**): §14 adds the **allocation counters**: the runtime variant `TN_ALLOC_COUNTERS` with the monotonic `u64` counters
> `tn_alloc_count` and `tn_free_count`, selected only for a test-mode build or a program that uses `bench` or
> `assert_no_leak`, so a normal build is byte-identical. The counters are orthogonal to the two variants of §13. Nothing
> is implemented; the class moves **Done (with recorded deferrals) -> Partial**.
>
> **Revision:** 9 (frozen) - rev 9 (2026-11-20, spec change; **implemented 2026-11-20**): §13 now defines **two** runtime variants. `TN_NO_GC` (the Phase 20 §13 no-GC mode) has no collector and serves allocation from the system allocator, with no header and no list; `tn_dealloc` really frees; only the `tn_gc_*` APIs abort. `TN_FREESTANDING` is reserved and keeps the rev 8 behaviour (every allocation aborts). Rev 8's single variant made a first stage impossible: nothing could allocate. Implementation: one runtime text behind the macro, selected by `runtime_source_with(true)` and part of the runtime cache key; `crates/runtime-c/tests/no_gc_runtime.rs` pins the block/free/abort behavior and the absence of `tn_gc_init`.
>
> **Revision:** 8 (frozen) - rev 8 (2026-11-20, spec change; **specified, not implemented**): §13 adds the **collector-free runtime variant** selected by the Phase 20 §13 no-GC mode: no `tn_gc_init`, no heap list, no collection, no collector-backed thread registration; the allocation entry points exist and abort with a message. The collecting runtime is unchanged.
>
> **Revision:** 7 (frozen) - rev 7 (2026-11-20): a block allocated as pointer-free is not scanned (Phase 50 rev 105, `allocate_atomic`); it is never a root for what it appears to point to, and the caller makes the promise. Conservative retention of every other block is unchanged.
>
> **Revision:** 6 (frozen) — rev 6 makes a raw pointer
> (`Ptr`/`NonNull`/`Pinned`/`AlignedPtr`) a **conservative traced slot** in
> `emit_trace_value` on both backends: the generated trace calls `marker(&slot)`
> for the pointer, and `tn_gc_mark_slot` marks only when the value lands in a
> managed object, so the block behind a raw pointer field of a descriptor'd
> object is never swept (A18-02, RC-07); P18.6.4 already permits the resulting
> over-retention. Rev 5 makes the collector and regions
> thread-safe (Phase 47 §1 runtime gate): the managed heap is guarded by a
> lock with atomic byte accounting, `tn_current_region` is thread-local,
> threads register their stack ranges (`tn_gc_thread_enter`/`tn_gc_thread_exit`),
> and collection is a cooperative stop-the-world rendezvous that parks all other
> registered mutators before tracing. This supersedes rev 4's single-threaded
> frozen assumption (§11 item 4, §5.7); the single-threaded path is observably
> unchanged.

</details>
> **Dependencies:** Phase 16
> **Inputs:** MIR with `Heap + Traced` decisions; type metadata requests
> **Outputs:** tracing mark-and-sweep collector, precise heap metadata, conservative stack/register roots, allocation integration, safe points
> **Estimate:** 5–6 weeks

---

## 1. Objective

Provide a safe managed fallback: a **tracing, non-moving, stop-the-world, mark-and-sweep** collector. Roots on the stack/registers are found **conservatively**; the managed heap is traced **precisely** via generated type metadata. Non-moving means stable addresses, simplifying FFI, debuggers, and (later) precise stack maps.

---

## 2. Scope

**In scope**
- Object header and metadata.
- Allocator with size classes / free lists.
- Mark and sweep.
- Conservative stack/register root scanning.
- Precise metadata-driven heap tracing.
- Allocation-triggered collection and safe points (single-threaded).

**Out of scope**
- Moving/compacting GC (post-MVP).
- Generational/incremental (post-MVP).
- Precise stack maps (post-MVP; the heap design already supports them).
- Finalizers (post-MVP).

---

## 3. Data model

<a id="P18.3.u1"></a>
<a id="P18.3.u2"></a>
<a id="P18.3.u3"></a>
<a id="P18.3.u4"></a>
<a id="P18.3.u5"></a>

```text
ObjectHeader = { mark: u8, desc: *TypeDesc, size: usize }   // stored before payload

TypeDesc = {
  size: usize,
  align: usize,
  trace: function(payload_ptr, marker) -> void,   // trace each managed pointer field
  fields: List<{ offset: usize, kind: FieldKind }> // optional; used to generate trace
}

FieldKind = ManagedPointer | Inline | Scalar

Heap = {
  free_lists: Map<size_class, List<ptr>>,
  all_objects: Set<ptr>,        // or a linked list through headers
  threshold: usize,
  allocated_bytes: usize
}

Roots = {
  global_roots: Set<ptr>,
  stack_bottom: ptr,            // registered at startup
}
```

---

## 4. Interfaces

<a id="P18.4.1"></a>
<a id="P18.4.2"></a>
<a id="P18.4.3"></a>

```text
tn_gc_init(stack_bottom: ptr)
tn_gc_alloc(size, align, desc: *TypeDesc) -> ptr
tn_gc_add_root(ptr)
tn_gc_remove_root(ptr)
tn_gc_collect()                       // stop-the-world
gc_mark(ptr, marker)                  // push to worklist if unmarked
gc_sweep()                            // free unmarked, clear marks
```

**Postconditions**

<a id="P18.4.p1"></a>

- `tn_gc_alloc` returns zeroed or initialized memory and registers the object.

<a id="P18.4.p2"></a>

- No live object is collected.

<a id="P18.4.p3"></a>

- Collection is triggered when allocation exceeds the threshold.

---

## 5. Algorithm

### 5.1 Initialization
`main` calls `tn_gc_init(stack_bottom)` where `stack_bottom` is the address of a local in `main` (the base of the stack grows downward on x86-64; scan from `stack_bottom` to the current stack pointer).

<a id="P18.5.2"></a>

### 5.2 Allocation
```text
tn_gc_alloc(size, align, desc):
    if not enough free block: grow heap (malloc a region)
    obj = pop free block of matching size class
    obj.header = { mark: 0, desc, size }
    if allocated_bytes + size > threshold: tn_gc_collect()
    return payload(obj)
```
Zeroing is optional; generated initialization ensures live fields are set before use.

<a id="P18.5.3"></a>
<a id="P18.5.3b"></a>

### 5.3 Mark (precise, heap-driven)
```text
tn_gc_collect():
    worklist = []
    scan_stack_conservatively(worklist)     // every word that looks like a heap pointer
    for root in global_roots: push(root)
    while worklist not empty:
        p = pop
        if p is not a valid object ptr: continue
        if p.header.mark: continue
        p.header.mark = 1
        p.header.desc.trace(payload, marker)   // pushes managed pointer fields
    gc_sweep()
```

<a id="P18.5.4a"></a>

### 5.4 Conservative stack/register scan
```text
scan_stack_conservatively(worklist):
    sp = current_stack_pointer
    for addr in [sp, stack_bottom):
        w = *(word*)addr
        if w is within a managed region AND aligned AND points to an object header:
            push(w)
```
- False positives are accepted (design §18): an integer that looks like a pointer keeps an object alive.

<a id="P18.5.4b"></a>

- Registers are handled by spilling callee-saved registers (or scanning via `setjmp`-like context save) before scanning.

### 5.5 Precise heap tracing

<a id="P18.5.5a"></a>

Each concrete type has a generated trace function derived from its layout:
```text
trace_User(payload, marker):
    marker(payload + offset(name))      // if name is a managed pointer type (string)
    // scalars (age) ignored
trace_Node(payload, marker):
    marker(payload + offset(parent))
    marker(payload + offset(children))  // children is a slice -> trace its pointer field
```

<a id="P18.5.5d"></a>

- Strings/slices: trace the `ptr` field; the pointed-to buffer is a separate managed object or inline buffer.

<a id="P18.5.5b"></a>

- Enums: switch on tag; trace only the active variant's managed fields.

<a id="P18.5.5c"></a>

- Optional/Result: trace the active payload.

<a id="P18.5.6"></a>

### 5.6 Sweep
```text
gc_sweep():
    for obj in all_objects:
        if obj.header.mark == 0:
            remove from all_objects; return block to free list
        else:
            obj.header.mark = 0
```

### 5.7 Safe points and STW
- **Single-threaded:** a collection at an allocation point is already stop-the-world.

<a id="P18.5.7a"></a>
<a id="P18.5.7b"></a>

- **Multiple threads (rev 5, Phase 47 §1):** collection is a cooperative
  stop-the-world rendezvous. The collector snapshots the registered mutators,
  raises the stop flag, and each mutator parks at its next allocation
  (`tn_gc_safepoint`), recording its stack pointer; the collector then traces its
  own stack and each parked thread's `[saved_sp, stack_bottom)` range before the
  sweep. Registration/unregistration synchronize with the stop-flag transition.
  A thread that blocks without reaching a safepoint must unregister first; a
  mutator must reach an allocation safepoint for a collection to complete.

<a id="P18.5.7c"></a>

- **Root visibility requirement:** all managed pointers must be reachable from the stack or the global root set at the collection point. Because Phase 16 keeps owned/traced values in locals and the conservative scan is used, this holds provided no live managed pointer is held only in a register that is neither spilled nor callee-saved. The codegen must therefore be **GC-safe at allocation calls**: values that are live across a `tn_gc_alloc` call are either in memory (stack slots) or in callee-saved registers. This is a frozen codegen constraint implemented with the entry-block alloca model (all locals are in memory).

---

## 6. Invariants

1. No live object collected.

<a id="P18.6.2"></a>

2. Every managed pointer field is traced by its type's trace function.
3. Object addresses never change (non-moving).
4. A conservative false positive only over-retains; it never frees a live object.
5. A block allocated as pointer-free (Phase 50 rev 105) is not scanned, so it never retains what it appears to point to; the allocation site promises that the block holds no pointer into managed memory, and the library promises it only for a `T.PointerFree` element type.

<a id="P18.6.5"></a>

5. Metadata exactly matches the concrete layout.

<a id="P18.6.6"></a>

6. Collection only at explicitly registered safe points.
7. (rev 5) A collection never frees an object reachable from any registered
   mutator's stack: other mutators are parked before tracing.

<a id="P18.6.8"></a>

8. (rev 5) Region arenas are per-thread; a region is exited only by the thread
   that entered it, and concurrent regions never share an arena chain.

---

## 7. Diagnostics

<a id="P18.7.u1"></a>

No user-facing diagnostics. Internal invariants (metadata mismatch, invalid header) are `E9xxx` ICEs. A debug heap validator (used only under a debug flag) may assert object integrity.

---

## 8. Test plan

<a id="P18.8.1"></a>
<a id="P18.8.2"></a>
<a id="P18.8.3"></a>
<a id="P18.8.4"></a>
<a id="P18.8.5"></a>
<a id="P18.8.6"></a>
<a id="P18.8.7"></a>

| Category | Cases |
|---|---|
| run-pass | allocate many objects, drop references, force collect, assert collected |
| run-pass | cyclic structure remains until unreachable, then collected |
| run-pass | object graph reachable only via a stack local survives collection |
| stress | allocation-heavy loop under a low threshold |
| unit | trace function per type kind (struct/enum/optional/result/slice/string) |
| unit | free list reuse; no double free |
| retention | known conservative false positives are documented and tolerated |

---

## 9. Acceptance (DoD)

1. The collector frees unreachable objects and never frees reachable ones.
2. Cyclic structures handled by tracing (not refcounting).
3. Type metadata generated and tested per kind.
4. Allocation stress passes with a low threshold.
5. Documented conservative-retention behavior.

---

## 10. Risks & mitigations

| Risk | Mitigation |
|---|---|
| Conservative scanning missing live roots | Ensure locals are memory-resident across allocation calls (entry-block alloca); spill callee-saved registers. |
| Metadata bugs | Generated from one layout source; per-kind tests. |
| Interior pointers | Recognize interior pointers into managed regions during conservative scanning, or document non-support. |
| Precise stack maps later | Heap metadata already precise; roots layer can be swapped. |

---

## 11. Frozen decisions

1. Tracing, non-moving, stop-the-world, mark-and-sweep.
2. Precise heap metadata; conservative stack/register roots.
3. Object header `{mark, desc, size}` before the payload.
4. Collection at allocation safe points. **Rev 5:** the runtime is thread-safe
   for multiple mutator threads (lock-guarded heap, thread-local regions,
   per-thread roots, and a cooperative stop-the-world park at allocations);
   the earlier "single-threaded for the MVP" restriction is superseded by
   Phase 47 §1 and its spec change. Concrete codegen still emits only the
   single-threaded surface until Phase 47 increments land.
5. Locals are memory-resident across allocation calls.
6. False-positive retention is acceptable.

## 12. Open decisions

- Precise stack maps (post-MVP). Conservative stack roots remain the baseline;
  the runtime spills callee-saved registers at every safepoint and at
  collection entry (`TN_GC_SPILL_CALLEE_SAVED`, P18.5.4b/A18-01), so a value
  live only in a callee-saved register stays visible, independent of
  `TN_GC_THRESHOLD`.
- Size-class free lists (the allocator currently `malloc`s per object and
  `free`s on sweep; no free-list reuse).
- Generational/incremental (post-MVP).
- Finalizers (post-MVP).
- Multiple mutator threads: **rev 5 lands the thread-safe runtime baseline**
  (TLS regions, per-thread roots, synchronized heap, STW park). The parallel
  surface exists (`ParallelFor` in MIR; `tn_parallel_for`, `tn_mutex_*` and
  `tn_channel_*` in the runtime) but executes as the single-slot fallback; the
  worker pool/executor remains future work owned by Phase 47 (§13 ledger).

---

## 13. Allocation without a collector (rev 9)

<a id="P18.13.1"></a>
1. **Variants and selection.** A build in the Phase 20 §13 no-GC mode links the runtime compiled with `TN_NO_GC`. `TN_FREESTANDING` is **reserved** for a freestanding profile (Phase 51) and is selected by no mode in this revision. Every other build links the runtime of §5. The variant is part of the runtime cache key (the runtime text is) and of the program cache key.
<a id="P18.13.2"></a>
2. **What `TN_NO_GC` omits.** The generated `main` does not call `tn_gc_init`; the object list, the mark and sweep phases, the block index, the pacing and `TN_GC_THRESHOLD`, the conservative stack scan and the mutator registry are absent. The thread backend (Phase 47) starts and joins threads without registering them with a collector.
<a id="P18.13.3"></a>
3. **What `TN_NO_GC` provides.** `tn_alloc`, `tn_alloc_desc`, `tn_default_alloc`, `tn_default_alloc_atomic` and the system entry points `tn_system_alloc`/`tn_system_free` return and release a **plain system block**: the base address of a `malloc`-family allocation (an aligned allocation when the alignment exceeds the platform's `malloc` alignment), zero-filled, with **no header and no list**. `tn_dealloc(ptr)`, `tn_default_dealloc(ptr)` and `tn_system_free(ptr)` release exactly that base with `free`. A failed allocation ends in `tn_alloc_abort`, as today. The type descriptor argument of `tn_alloc_desc` is ignored.
<a id="P18.13.4"></a>
4. **What aborts.** `tn_gc_alloc`, `tn_gc_alloc_desc`, `tn_gc_collect`, `tn_gc_pin`/`tn_gc_unpin` and any other API that needs the collector terminate the process with the Phase 53 §2.9 mechanism (a `typednative: ...` line, then `abort()`; message: a collector API was reached in a collector-free build). This is a backstop: Phase 20 §13 makes every such use a compile error.
<a id="P18.13.5"></a>
5. **The collecting runtime.** It gains `tn_system_alloc`/`tn_system_free` (plain `malloc` blocks outside the collector, so `SystemAllocator` works in both modes) and is otherwise unchanged: its `tn_dealloc` and `tn_default_dealloc` stay no-ops because its blocks carry a header and sit on the collector's list (releasing them with `free` would be wrong).
<a id="P18.13.6"></a>
6. **`TN_FREESTANDING` (reserved).** Every allocation entry point terminates as in item 4. Nothing selects it; the freestanding profile will.
<a id="P18.13.7"></a>
7. **Tests.** The variant compiles with the runtime unit harness (`crates/runtime-c/tests`); a no-GC program runs with `tn_gc_init` absent from its object (symbol assertion); a C harness checks that `tn_alloc`/`tn_dealloc` pair up (allocations equal frees), that a block is the plain base (no header), and that each `tn_gc_*` entry aborts with the message; a build outside the mode is byte-identical to today.

## 14. Allocation counters (rev 10)

**Status: items 1-3 implemented (2026-11-20); the readers are public since rev 11.** The runtime variant `TN_ALLOC_COUNTERS` is selected by the driver when the emitted program names `tn_alloc_count` or `tn_free_count` (a program that declares them as `extern(native)`; `bench` and `assert_no_leak` will name them the same way); counting sites are the collector block, the region arena block and `tn_system_alloc`/`tn_system_free`. Tests: `crates/runtime-c/tests/alloc_counters.rs`, `tests/time/alloc_counters.tn`, `tests/no_gc/alloc_counters_pair.tn`. Decision record:
[`docs/design/testing-timing-benchmarking-design.md`](../design/testing-timing-benchmarking-design.md) (§9).

1. **A variant, never the default.** The counters are the runtime variant `TN_ALLOC_COUNTERS`, orthogonal to the two
   variants of §13. The compiler selects it when the compilation is in test mode (Phase 44 §25) or a source of the
   program **outside the standard library** names `alloc_count`, `free_count`, `assert_no_leak` or `bench(` (the library
   declares the readers for every importer, so the emitted IR cannot decide); every other build links a runtime with **no
   counting code**: its allocation entry points are byte-identical to the build without this section and the readers
   are constant zero (asserted by a symbol test), so the hot path of a normal build pays nothing. The variant is part of the runtime cache key and of the
   program cache key.
2. **What is counted.** `tn_alloc_count` counts the calls of the allocation entry points (`tn_alloc`, `tn_alloc_desc`,
   `tn_alloc_atomic` and the `DefaultAllocator` facade) and `tn_free_count` counts the blocks released through
   `tn_dealloc`/`tn_default_dealloc`. Both are monotonic `u64` values updated with relaxed atomic operations; they count
   calls, not bytes (a byte counter would be additive). Allocations through `with_allocator` are not counted unless that
   allocator is instrumented; the default allocator is the scope. The readers are public as `core.mem.alloc_count()` and
   `core.mem.free_count()` (rev 11, Phase 50 section 4.1.2); `bench` and `core.testing` are built on them.
3. **Meaning per runtime.** In `TN_NO_GC` `tn_dealloc` really frees, so `tn_alloc_count - tn_free_count` is the number of
   live default-path blocks. In the collecting runtime `tn_dealloc` is a no-op: the allocation counter counts churn, the
   free counter does not pair, `bench` reports allocations rather than leaks, and `assert_no_leak` is unavailable
   (Phase 20 §13, **E2006**).
4. **Tests.** `crates/runtime-c/tests/alloc_counters.rs`: the counters increment and pair under `TN_NO_GC`; the
   collecting runtime reports churn; a build without `TN_ALLOC_COUNTERS` contains no counter symbol and the
   allocation entry points are unchanged.
