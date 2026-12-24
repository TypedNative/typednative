//! Shared C runtime fragments linked by both codegen backends.
//!
//! The GC is a **non-moving, stop-the-world, mark-and-sweep** collector. Roots
//! are found conservatively by scanning the stack and live heap payloads; the
//! heap is an intrusive list of objects. This is a conservative collector
//! (Boehm-style): it never frees a live object, at the cost of occasionally
//! retaining garbage. Precise heap metadata/descriptors are a later refinement
//! (see `docs/plans/CHANGELOG.md`).
//!
//! This fragment defines the GC core (`tn_gc_init`, `tn_gc_alloc`,
//! `tn_gc_collect`). [`STD_WRAPPERS`] adds the shared `tn_alloc`/`tn_dealloc` and the
//! number/bool-to-string wrappers; each backend defines only `tn_string_clone`,
//! `tn_concat_str` and `tn_string_eq` itself (they differ in string-return ABI).
//!
//! **Thread safety (Phase 47 §1 runtime gate).** The collector and the region
//! bookkeeping are safe under concurrent mutators:
//! - the managed heap (`tn_gc_objects`, `tn_gc_bytes`) is guarded by a spin lock;
//! - the region stack (`tn_current_region`) is `_Thread_local`, so each thread
//!   owns its arena chain and a region may only be exited by the thread that
//!   entered it;
//! - every mutator thread registers its stack range with `tn_gc_thread_enter`;
//!   collection is a cooperative stop-the-world rendezvous (`tn_gc_safepoint`
//!   at each allocation) that parks all other registered mutators before
//!   tracing, so their stacks are stable while scanned.
//!
//! A mutator must reach a safepoint (allocation) for a collection to complete.
//! A thread that blocks without a safepoint must call `tn_gc_thread_exit`
//! before blocking, and every thread that allocates must register. This mirrors
//! Phase 47's frozen rule that blocking operations are safepoints.

/// The `tn_typedesc` field layout as LLVM IR: `{ size, align, trace, drop }`,
/// i.e. `{ i64, i64, ptr, ptr }` on every v1 target. `codegen-llvm` builds
/// every descriptor global from this string, and the C runtime static-asserts
/// the same size and offsets, so the two definitions cannot silently drift
/// (CR-runtime-c-08).
pub const TN_TYPEDESC_IR: &str = "{ i64, i64, ptr, ptr }";

pub const GC_RUNTIME: &str = concat!(
    include_str!("async_io.h"),
    include_str!("async_runtime.h"),
    r#"
/* Prerequisites (CR-runtime-c-11). The fragment is self-contained for the C library: it
   includes the headers it uses (<stdint.h>, <stdio.h>, <stdlib.h>, <string.h>,
   <stdatomic.h>, <stddef.h>), so it needs only a hosted libc with C11 atomics. The thread
   backend below picks the platform API: `_WIN32` uses <windows.h>; `__unix__`/`__APPLE__`
   use <pthread.h> and <unistd.h> (`sysconf`); any other target compiles the single-slot
   stub. The POSIX and stub branches are exercised on every `cargo test` by
   `tests/posix_backend.rs`. The including translation unit must declare `tn_string` before
   any wrapper that uses it (see `STD_WRAPPERS`). */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdatomic.h>
#include <errno.h>
#include <stddef.h>

/* Spills every callee-saved register into this function's frame (Phase 18
   §5.4b, A18-01): a live managed pointer held only in a callee-saved register
   is otherwise invisible to the conservative stack scan once the codegen's
   entry-block alloca model stops holding (mem2reg at -O1+, and the C backend's
   own register allocation). `__builtin_unwind_init` is GCC/Clang's primitive
   for exactly this and must be expanded in the function whose frame is scanned,
   so it is a macro rather than a helper. On a compiler without it the
   collector stays conservative and the entry-block alloca model is the only
   root guarantee.

   On x86-64 the callee-saved registers are read explicitly into `buf` (a local
   array the caller's frame scans): `__builtin_unwind_init` does not spill them
   reliably, and clang on Windows x64 saved only the registers the collector
   itself used, so a managed pointer the mutator keeps in another callee-saved
   register was missed (A15-02: a corrupted managed string under
   TN_GC_THRESHOLD=1 at -O2). The feature test must accept clang in MSVC mode:
   the project's clang does not define `__GNUC__` there, so the original
   `__GNUC__`-only guard fell through to the no-op branch and the explicit spill
   never ran; that was the residual defect (5/100 with the guard inactive,
   200/200 with it active). A15-02 stays partial until the escaping
   Heap+Owned promotion is enabled and stress-tested on both backends. */
#if (defined(__GNUC__) || defined(__clang__)) && \
    (defined(__x86_64__) || defined(_M_X64))
#define TN_GC_SPILL_WORDS 8
#define TN_GC_SPILL_CALLEE_SAVED(buf)                                     \
    do {                                                                  \
        __asm__ volatile("movq %%rbx, %0" : "=m"((buf)[0]));              \
        __asm__ volatile("movq %%rbp, %0" : "=m"((buf)[1]));              \
        __asm__ volatile("movq %%rdi, %0" : "=m"((buf)[2]));              \
        __asm__ volatile("movq %%rsi, %0" : "=m"((buf)[3]));              \
        __asm__ volatile("movq %%r12, %0" : "=m"((buf)[4]));              \
        __asm__ volatile("movq %%r13, %0" : "=m"((buf)[5]));              \
        __asm__ volatile("movq %%r14, %0" : "=m"((buf)[6]));              \
        __asm__ volatile("movq %%r15, %0" : "=m"((buf)[7]));              \
    } while (0)
#elif defined(__GNUC__)
#define TN_GC_SPILL_WORDS 1
#define TN_GC_SPILL_CALLEE_SAVED(buf) __builtin_unwind_init()
#else
#define TN_GC_SPILL_WORDS 1
#define TN_GC_SPILL_CALLEE_SAVED(buf) ((void)(buf))
#endif

/* Precise heap metadata (Phase 18): a descriptor describes one concrete object
   type and traces its managed-pointer fields. A null `desc` (or null `trace`)
   falls back to the conservative payload scan. */
typedef struct tn_typedesc {
    size_t size;
    size_t align;
    void (*trace)(void* payload, size_t size, void (*marker)(void* slot));
    /* Phase 17 §6.6 (A17-01): the object's deterministic destructor, or null.
       The collector never calls it — a GC must not run user code; a closure's
       drop site calls it (through `tn_drop_desc`) and then releases the
       storage. */
    void (*drop)(void* payload, size_t size);
} tn_typedesc;

/* CR-runtime-c-08: the LLVM backend emits this layout as TN_TYPEDESC_IR
   (`{ i64, i64, ptr, ptr }`); keep the C definition pinned to it. */
_Static_assert(sizeof(tn_typedesc) == 2 * sizeof(size_t) + 2 * sizeof(void*),
               "tn_typedesc layout changed: update runtime_c::TN_TYPEDESC_IR");
_Static_assert(offsetof(tn_typedesc, size) == 0, "tn_typedesc.size offset");
_Static_assert(offsetof(tn_typedesc, align) == sizeof(size_t),
               "tn_typedesc.align offset");
_Static_assert(offsetof(tn_typedesc, trace) == 2 * sizeof(size_t),
               "tn_typedesc.trace offset");
_Static_assert(offsetof(tn_typedesc, drop) == 3 * sizeof(size_t),
               "tn_typedesc.drop offset");

/* A short pause used while spinning in the GC's lock/rendezvous loops. The
   lock helpers are shared by the collector and by the public ABI's leak
   registry, so they stay available in both runtime variants (Phase 18 §13). */
static void tn_gc_cpu_relax(void) {
#if defined(__x86_64__) || defined(__i386__)
    __builtin_ia32_pause();
#endif
}

static void tn_gc_lock(atomic_flag* l) {
    while (atomic_flag_test_and_set_explicit(l, memory_order_acquire))
        tn_gc_cpu_relax();
}

static void tn_gc_unlock(atomic_flag* l) {
    atomic_flag_clear_explicit(l, memory_order_release);
}

/* Allocation counters (Phase 18 section 14). A runtime variant, never the default: without
   `TN_ALLOC_COUNTERS` the macros are empty and neither the counters nor their readers
   exist, so the allocation entry points are byte-identical to a build that never heard of
   them. The compiler selects the variant when the program names `tn_alloc_count` or
   `tn_free_count`. Both count calls with relaxed atomics: one for every block taken from
   the collector, an arena or the system, one for every block released through
   `tn_system_free` (so the collecting runtime, whose `tn_dealloc` is a no-op, reports churn
   and no frees, and `TN_NO_GC` reports a live-block count). */
#ifdef TN_ALLOC_COUNTERS
static _Atomic uint64_t tn_alloc_counter;
static _Atomic uint64_t tn_free_counter;
#define TN_COUNT_ALLOC() ((void)atomic_fetch_add_explicit(&tn_alloc_counter, 1, memory_order_relaxed))
#define TN_COUNT_FREE() ((void)atomic_fetch_add_explicit(&tn_free_counter, 1, memory_order_relaxed))
uint64_t tn_alloc_count(void) { return atomic_load_explicit(&tn_alloc_counter, memory_order_relaxed); }
uint64_t tn_free_count(void) { return atomic_load_explicit(&tn_free_counter, memory_order_relaxed); }
#else
#define TN_COUNT_ALLOC() ((void)0)
#define TN_COUNT_FREE() ((void)0)
/* Without the variant the readers are constant zero: `core.mem` declares them for every
   program that imports it, so the symbol must link, but the compiler selects the variant
   for every program whose sources name a counter, so no program observes this zero. */
uint64_t tn_alloc_count(void) { return 0; }
uint64_t tn_free_count(void) { return 0; }
#endif

/* The system allocator entry points live after the collector in this file; the
   no-GC variant reaches them from the earliest allocation entry, so they are
   declared here. */
void* tn_system_alloc(uint64_t size, uint64_t align);
void tn_system_free(void* p, uint64_t align);

#ifdef TN_NO_GC
/* Phase 18 §13 item 4: the collector API is a backstop under `TN_NO_GC`.
   Phase 20 §13 makes every such use a compile error. */
static void tn_no_gc_abort(void) {
    fputs("typednative: a collector API was reached in a collector-free build\n", stderr);
    abort();
}
#endif

#ifndef TN_NO_GC
typedef struct tn_gcobj {
    unsigned char mark;
    unsigned char fin; /* Phase 53 section 2.24: a host-object proxy, queued on sweep if unreleased */
    size_t size;
    void* desc;
    struct tn_gcobj* next;
    void* payload;
} tn_gcobj;

static void tn_proxy_swept(void* payload);
static void* tn_gc_alloc_gc_ex(size_t size, size_t align, void* desc, unsigned char fin);

static tn_gcobj* tn_gc_objects = 0;
/* Exact list length under tn_gc_heap_lock. Index sizing must not walk the
   cold allocation list a second time during a stop. */
static size_t tn_gc_objects_len;
/* Allocation-triggered collection threshold. `tn_gc_min_threshold` is the
   initial value (and the floor); `TN_GC_THRESHOLD` sets it and pins the trigger
   to that fixed value (A18-05: no pacing, so tests can force a collection at
   every allocation). Otherwise each sweep sets the trigger to twice the live
   bytes, so the cost of collections stays proportional to allocation. */
static size_t tn_gc_min_threshold = 1048576;
static int tn_gc_threshold_pinned = 0;
static atomic_size_t tn_gc_threshold = 1048576;

/* Managed-heap bookkeeping. `tn_gc_objects` and the sweep are guarded by
   `tn_gc_heap_lock`; `tn_gc_bytes` is atomic so the allocation-triggered
   threshold test is data-race-free. */
static atomic_flag tn_gc_heap_lock = ATOMIC_FLAG_INIT;
static atomic_size_t tn_gc_bytes = 0;

/* --- Thread-safe stop-the-world coordination ---------------------------- */
/* SPEC-GAP (phase-47 §1, T-G13): the spec requires "per-thread GC roots/stack
   scan" and an "STW handshake at collection" but does not fix the rendezvous
   protocol or its liveness precondition. Chosen: cooperative park at every
   allocation; a mutator must reach an allocation safepoint for a collection to
   complete, and a thread that blocks without one must call `tn_gc_thread_exit`
   first. See the T-G13 delivery report. */
/* `tn_gc_reg_lock` guards the thread registry and the stop flag transition.
   `tn_gc_stop` is raised by the collecting thread; `tn_gc_parked` counts
   mutators currently parked in `tn_gc_safepoint`; `tn_gc_collecting` admits a
   single collector at a time. */
static atomic_flag tn_gc_reg_lock = ATOMIC_FLAG_INIT;
static atomic_int tn_gc_stop = 0;
static atomic_int tn_gc_parked = 0;

/* Only the stop path enters this mutex. No registry or heap lock may
   be held while sleeping. Separate queues keep the last arrival from
   waking a peer instead of the collector. */
#if defined(_WIN32) || defined(__unix__) || defined(__APPLE__)
#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
static SRWLOCK tn_gc_gate = SRWLOCK_INIT;
static CONDITION_VARIABLE tn_gc_resume = CONDITION_VARIABLE_INIT;
static CONDITION_VARIABLE tn_gc_arrived = CONDITION_VARIABLE_INIT;
static void tn_gc_gate_lock(void) { AcquireSRWLockExclusive(&tn_gc_gate); }
static void tn_gc_gate_unlock(void) { ReleaseSRWLockExclusive(&tn_gc_gate); }
static void tn_gc_sleep(CONDITION_VARIABLE *cv) {
    if (!SleepConditionVariableSRW(cv, &tn_gc_gate, INFINITE, 0)) abort();
}
static void tn_gc_signal(void) { WakeConditionVariable(&tn_gc_arrived); }
static void tn_gc_wake_all(void) { WakeAllConditionVariable(&tn_gc_resume); }
#else
#include <pthread.h>
static pthread_mutex_t tn_gc_gate = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t tn_gc_resume = PTHREAD_COND_INITIALIZER;
static pthread_cond_t tn_gc_arrived = PTHREAD_COND_INITIALIZER;
static void tn_gc_gate_lock(void) { pthread_mutex_lock(&tn_gc_gate); }
static void tn_gc_gate_unlock(void) { pthread_mutex_unlock(&tn_gc_gate); }
static void tn_gc_sleep(pthread_cond_t *cv) {
    if (pthread_cond_wait(cv, &tn_gc_gate)) abort();
}
static void tn_gc_signal(void) { pthread_cond_signal(&tn_gc_arrived); }
static void tn_gc_wake_all(void) { pthread_cond_broadcast(&tn_gc_resume); }
#endif

static int tn_gc_target;

/* Only registered, active mutators contribute to the rendezvous.
   New arrivals and threads leaving blocking regions wait without
   changing the count or their published stack. */
static void tn_gc_wait_stop(int active) {
    tn_gc_gate_lock();
    if (active && ++tn_gc_parked == tn_gc_target) tn_gc_signal();
    while (atomic_load_explicit(&tn_gc_stop, memory_order_acquire))
        tn_gc_sleep(&tn_gc_resume);
    if (active && --tn_gc_parked == 0) tn_gc_signal();
    tn_gc_gate_unlock();
}

static void tn_gc_wait_arrivals(int others) {
    if (!others) return;
    tn_gc_gate_lock();
    tn_gc_target = others;
    while (tn_gc_parked < others) tn_gc_sleep(&tn_gc_arrived);
    tn_gc_gate_unlock();
}

static void tn_gc_restart(void) {
    tn_gc_gate_lock();
    atomic_store_explicit(&tn_gc_stop, 0, memory_order_release);
    tn_gc_wake_all();
    /* Keep the collector role until every participant has left this stop. */
    while (tn_gc_parked) tn_gc_sleep(&tn_gc_arrived);
    tn_gc_gate_unlock();
}
#else
static void tn_gc_wait_stop(int active) {
    if (active) ++tn_gc_parked;
    while (atomic_load_explicit(&tn_gc_stop, memory_order_acquire)) tn_gc_cpu_relax();
    if (active) --tn_gc_parked;
}
static void tn_gc_wait_arrivals(int others) {
    while (tn_gc_parked < others) tn_gc_cpu_relax();
}
static void tn_gc_restart(void) {
    atomic_store_explicit(&tn_gc_stop, 0, memory_order_release);
    while (tn_gc_parked) tn_gc_cpu_relax();
}
#endif

/* Opt-in process totals. Collector durations are wall time. Registry
   contention is summed over threads and can overlap collector work. */
int64_t tn_clock_monotonic_ns(void);
static int tn_gc_profile;
static _Atomic(long long) tn_gc_reg_misses, tn_gc_reg_wait;
static _Atomic(long long) tn_gc_cycles, tn_gc_sync_ns, tn_gc_trace_ns, tn_gc_resume_ns;

static _Atomic(long long) tn_gc_page_cycles;
static _Atomic(long long) tn_gc_index_ns, tn_gc_roots_ns, tn_gc_drain_ns, tn_gc_sweep_ns;

static void tn_gc_report(void) {
    fprintf(stderr, "TN_GC_PROFILE cycles=%lld safepoint_ns=%lld trace_ns=%lld "
            "resume_ns=%lld registry_misses=%lld registry_wait_ns=%lld "
            "index_ns=%lld roots_ns=%lld drain_ns=%lld sweep_ns=%lld page_cycles=%lld\n",
            atomic_load(&tn_gc_cycles), atomic_load(&tn_gc_sync_ns),
            atomic_load(&tn_gc_trace_ns), atomic_load(&tn_gc_resume_ns),
            atomic_load(&tn_gc_reg_misses), atomic_load(&tn_gc_reg_wait),
            atomic_load(&tn_gc_index_ns), atomic_load(&tn_gc_roots_ns),
            atomic_load(&tn_gc_drain_ns), atomic_load(&tn_gc_sweep_ns),
            atomic_load(&tn_gc_page_cycles));
}

static void tn_gc_registry_lock(void) {
    if (!atomic_flag_test_and_set_explicit(&tn_gc_reg_lock, memory_order_acquire)) return;
    int64_t start = tn_gc_profile ? tn_clock_monotonic_ns() : 0;
    tn_gc_lock(&tn_gc_reg_lock);
    if (tn_gc_profile) {
        atomic_fetch_add_explicit(&tn_gc_reg_wait, tn_clock_monotonic_ns() - start, memory_order_relaxed);
        atomic_fetch_add_explicit(&tn_gc_reg_misses, 1, memory_order_relaxed);
    }
}
static atomic_int tn_gc_collecting = 0;

typedef struct tn_gc_thread {
    char* stack_bottom;
    char* saved_sp;
    struct tn_gc_thread* next;
    /* Inside a blocking region (`TN_GC_BLOCKING`): not waited for by a collection, whose
       scan covers `[saved_sp, stack_bottom)` instead. Guarded by `tn_gc_reg_lock`. */
    int blocked;
} tn_gc_thread;

static tn_gc_thread* tn_gc_threads = 0;
static _Thread_local tn_gc_thread* tn_gc_self = 0;
static _Thread_local void* tn_gc_stack_bottom = 0;
#endif

/* A request the allocator cannot honor is fatal: the runtime never returns a
   weaker alignment or a null block (Phase 32 §5.3 / P32.2.18, A32-07). */
static void tn_alloc_abort(const char* what) {
    fprintf(stderr, "typednative: allocation failure: %s\n", what);
    abort();
}

/* A broken allocator invariant (the E9xxx ICE of Phase 32 §7): the compiler is
   expected to bound the request, so reaching this point is an internal error. */
static void tn_alloc_ice(const char* what) {
    fprintf(stderr, "typednative: internal error: %s\n", what);
    abort();
}

static int tn_align_is_pow2(size_t align) {
    return align != 0 && (align & (align - 1)) == 0;
}

/* The aligned-allocation budget, rejecting a `size + align` (or header) wrap
   instead of under-allocating. */
static size_t tn_alloc_total(size_t size, size_t align, size_t header) {
    if (size > (size_t)-1 - align) tn_alloc_abort("allocation size overflow");
    size_t need = size + align;
    if (need > (size_t)-1 - header) tn_alloc_abort("allocation size overflow");
    return header + need;
}

/* Rounds `p` up to an `align`-byte boundary (align a power of two). A
   non-power-of-two request is a bug in the caller, never silently weakened. */
static void* tn_align_ptr(void* p, size_t align) {
    if (align <= 1) return p;
    if (!tn_align_is_pow2(align)) tn_alloc_ice("alignment is not a power of two");
    uintptr_t a = (uintptr_t)p;
    return (void*)((a + (align - 1)) & ~(uintptr_t)(align - 1));
}

#ifndef TN_NO_GC
static void tn_gc_scan(char* lo, char* hi);
static void tn_gc_mark_slot(void* slot);

/* Fallback sorted (payload start, object) index for the running collection
   (A18-05). Built at the start of `tn_gc_mark_and_sweep` and freed after the
   sweep, so a candidate pointer is resolved in O(log n) instead of walking the
   whole object list. Outside a collection the lookup walks the list. */
typedef struct tn_gc_span { uintptr_t lo; tn_gcobj* o; } tn_gc_span;
static tn_gc_span* tn_gc_index = 0;
static size_t tn_gc_index_len = 0;

static int tn_gc_span_cmp(const void* a, const void* b) {
    uintptr_t x = ((const tn_gc_span*)a)->lo;
    uintptr_t y = ((const tn_gc_span*)b)->lo;
    return (x > y) - (x < y);
}

/* Stable byte passes on payload addresses. Skip digits common to all
   objects (typically the high address bytes). Return the live buffer to
   avoid copying the final pass back. Both inputs have n entries. */
static tn_gc_span* tn_gc_radix(tn_gc_span* src, tn_gc_span* dst, size_t n,
                               uintptr_t varying) {
    for (unsigned shift = 0; varying; shift += 8, varying >>= 8) {
        if (!(varying & 255)) continue;
        size_t pos[256] = {0};
        for (size_t i = 0; i < n; i++) pos[(src[i].lo >> shift) & 255]++;
        size_t start = 0;
        for (size_t i = 0; i < 256; i++) {
            size_t count = pos[i];
            pos[i] = start;
            start += count;
        }
        for (size_t i = 0; i < n; i++) {
            size_t digit = (src[i].lo >> shift) & 255;
            dst[pos[digit]++] = src[i];
        }
        tn_gc_span* tmp = src;
        src = dst;
        dst = tmp;
    }
    return src;
}

static tn_gc_span* tn_gc_build_index(size_t n) {
    if (!n || n > SIZE_MAX / sizeof(tn_gc_span)) return 0;
    tn_gc_span* idx = malloc(n * sizeof(*idx));
    if (!idx) return 0;
    uintptr_t varying = 0;
    size_t i = 0;
    for (tn_gcobj* o = tn_gc_objects; o; o = o->next, i++) {
        idx[i].lo = (uintptr_t)o->payload;
        idx[i].o = o;
        varying |= idx[i].lo ^ idx[0].lo;
    }
    /* Keep the comparison sort for small heaps and low memory. */
    tn_gc_span* scratch = n >= 256 ? malloc(n * sizeof(*idx)) : 0;
    if (!scratch) {
        qsort(idx, n, sizeof(*idx), tn_gc_span_cmp);
        return idx;
    }
    tn_gc_span* sorted = tn_gc_radix(idx, scratch, n, varying);
    free(sorted == idx ? scratch : idx);
    return sorted;
}

/* One collection owns the page directory while all mutators are stopped.
   Logical 1 KiB pages keep collision chains short for small allocations.
   Links are one-based. Page offsets reject most candidates without reading
   the object header. Always verify the full address after a hash hit. */
enum { TN_GC_PAGE_SHIFT = 10, TN_GC_PAGE_SIZE = 1 << TN_GC_PAGE_SHIFT };
typedef struct {
    tn_gcobj* object;
    uint32_t next;
    uint16_t first, end;
} tn_gc_page_ref;
typedef struct {
    uint32_t* heads;
    tn_gc_page_ref* refs;
    size_t mask;
    uintptr_t low, high;
} tn_gc_pages;
static tn_gc_pages tn_gc_directory;

static size_t tn_gc_bucket(uintptr_t page, size_t mask) {
    page ^= page >> 16;
    return (page * (uintptr_t)0x9e3779b1u) & mask;
}

static int tn_gc_build_pages(size_t n) {
    /* Bound both work and space for sparse heaps with huge payloads.
       At most 1.5 references per object on average and <2 heads per
       object, within the previous two-array radix peak on 64-bit. */
    if (n < 256 || n > UINT32_MAX / 2 || n > SIZE_MAX / sizeof(tn_gc_page_ref) / 2)
        return 0;
    size_t capacity = n + n / 2;
    size_t buckets = 1;
    while (buckets < n) buckets <<= 1;
    uint32_t* heads = calloc(buckets, sizeof(*heads));
    if (!heads) return 0;
    tn_gc_page_ref* refs = malloc(capacity * sizeof(*refs));
    if (!refs) { free(heads); return 0; }

    size_t used = 0;
    uintptr_t low = UINTPTR_MAX, high = 0;
    for (tn_gcobj* o = tn_gc_objects; o; o = o->next) {
        if (!o->size) continue;
        uintptr_t lo = (uintptr_t)o->payload;
        uintptr_t last = lo + (o->size - 1);
        uintptr_t first_page = lo >> TN_GC_PAGE_SHIFT;
        uintptr_t last_page = last >> TN_GC_PAGE_SHIFT;
        if (last_page - first_page >= capacity - used) {
            free(refs);
            free(heads);
            return 0;
        }
        if (lo < low) low = lo;
        if (last > high) high = last;
        for (uintptr_t page = first_page; page <= last_page; ++page) {
            size_t slot = tn_gc_bucket(page, buckets - 1);
            tn_gc_page_ref* ref = &refs[used++];
            ref->object = o;
            ref->next = heads[slot];
            ref->first = page == first_page ? lo & (TN_GC_PAGE_SIZE - 1) : 0;
            ref->end = page == last_page ? (last & (TN_GC_PAGE_SIZE - 1)) + 1 : TN_GC_PAGE_SIZE;
            heads[slot] = (uint32_t)used;
        }
    }
    tn_gc_directory = (tn_gc_pages){ heads, refs, buckets - 1, low, high };
    return 1;
}

static void tn_gc_release_pages(void) {
    free(tn_gc_directory.heads);
    free(tn_gc_directory.refs);
    tn_gc_directory = (tn_gc_pages){0};
}

static tn_gcobj* tn_gc_page_lookup(uintptr_t c) {
    const tn_gc_pages* d = &tn_gc_directory;
    if (c < d->low || c > d->high) return 0;
    size_t slot = tn_gc_bucket(c >> TN_GC_PAGE_SHIFT, d->mask);
    unsigned offset = c & (TN_GC_PAGE_SIZE - 1);
    uint32_t link = d->heads[slot];
    while (link) {
        const tn_gc_page_ref* ref = &d->refs[link - 1];
        if (offset >= ref->first && offset < ref->end) {
            tn_gcobj* o = ref->object;
            if (c - (uintptr_t)o->payload < o->size) return o;
        }
        link = ref->next;
    }
    return 0;
}

static tn_gcobj* tn_gc_header(void* p) {
    uintptr_t c = (uintptr_t)p;
    if (tn_gc_directory.heads) return tn_gc_page_lookup(c);
    if (!tn_gc_index) {
        for (tn_gcobj* o = tn_gc_objects; o; o = o->next) {
            uintptr_t payload = (uintptr_t)o->payload;
            if (c >= payload && c < payload + o->size) return o;
        }
        return 0;
    }
    /* Conservative scans also encounter small integers and addresses
       outside the managed heap. Reject those before the binary search. */
    if (c < tn_gc_index[0].lo) return 0;
    tn_gc_span* last = &tn_gc_index[tn_gc_index_len - 1];
    if (c >= last->lo) return c - last->lo < last->o->size ? last->o : 0;
    /* Last span whose start is <= c. */
    size_t lo = 1, hi = tn_gc_index_len - 1;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (tn_gc_index[mid].lo <= c) lo = mid + 1;
        else hi = mid;
    }
    tn_gc_span* s = &tn_gc_index[lo - 1];
    return c - s->lo < s->o->size ? s->o : 0;
}

/* Marking worklist (P18.5.3): an explicit, growable stack of marked objects
   whose fields are still to be traced. Marking pushes and never recurses, so
   the depth of a linked structure does not affect the C stack. */
static tn_gcobj** tn_gc_mark_stack = 0;
static size_t tn_gc_mark_len = 0;
static size_t tn_gc_mark_cap = 0;

static void tn_gc_push(tn_gcobj* o) {
    if (tn_gc_mark_len == tn_gc_mark_cap) {
        size_t cap = tn_gc_mark_cap ? tn_gc_mark_cap * 2 : 1024;
        tn_gcobj** s = (tn_gcobj**)realloc(tn_gc_mark_stack, cap * sizeof(tn_gcobj*));
        /* Dropping an object here would free a live one, so this cannot be skipped. */
        if (!s) {
            fputs("typednative: out of memory (GC mark stack)\n", stderr);
            abort();
        }
        tn_gc_mark_stack = s;
        tn_gc_mark_cap = cap;
    }
    tn_gc_mark_stack[tn_gc_mark_len++] = o;
}

/* Marks the object `p` points into and queues it for tracing. */
static void tn_gc_mark(void* p) {
    tn_gcobj* o = tn_gc_header(p);
    if (!o || o->mark) return;
    o->mark = 1;
    tn_gc_push(o);
}

/* Marks the object referenced by a managed-pointer slot (precise tracing). */
static void tn_gc_mark_slot(void* slot) {
    if (!slot) return;
    void* p = *(void**)slot;
    if (p) tn_gc_mark(p);
}

/* Pops queued objects and traces them until the worklist is empty. Each object
   is queued once (its mark is set before the push), so this terminates. */
static void tn_gc_drain(void) {
    while (tn_gc_mark_len) {
        tn_gcobj* o = tn_gc_mark_stack[--tn_gc_mark_len];
        if (o->desc) {
            tn_typedesc* d = (tn_typedesc*)o->desc;
            if (d->trace) {
                d->trace(o->payload, o->size, tn_gc_mark_slot);
                continue;
            }
        }
        tn_gc_scan((char*)o->payload, (char*)o->payload + o->size);
    }
}

static void tn_gc_scan(char* lo, char* hi) {
    /* Align up to the first word boundary before stepping by `sizeof(void*)`.
       The stack range starts at the unaligned address of a stack temporary
       (`&local` in the safepoint); scanning from an arbitrary byte offset
       would read every word-sized root misaligned and silently find nothing
       (Phase 18 DoD 1: reachable objects are never freed). Stack slots and
       heap payloads are word-aligned on the target ABI, so aligning up can
       skip no legitimate pointer. */
    uintptr_t start =
        ((uintptr_t)lo + sizeof(void*) - 1) & ~(uintptr_t)(sizeof(void*) - 1);
    char* p = (char*)start;
    while (p + sizeof(void*) <= hi) {
        void* w = *(void**)p;
        if (w) tn_gc_mark(w);
        p += sizeof(void*);
    }
}

/* Parks the calling mutator until an in-progress collection finishes. Called at
   every allocation, so a collection only waits for mutators that are running:
   they reach this point, record their stack pointer, and wait. */
static void tn_gc_safepoint(void) {
    if (!atomic_load_explicit(&tn_gc_stop, memory_order_acquire)) return;
    tn_gc_thread* self = tn_gc_self;
    if (!self) return;
    /* A18-01: spill callee-saved registers before recording the stack pointer,
       so `saved_sp` sits below the saved area and the collector's scan of
       `[saved_sp, stack_bottom)` sees every register-resident root. */
    void* regs[TN_GC_SPILL_WORDS];
    TN_GC_SPILL_CALLEE_SAVED(regs);
    char* sp = (char*)&self;
    if ((char*)regs < sp) sp = (char*)regs;
    self->saved_sp = sp;
    tn_gc_wait_stop(1);
}

/* Adds the calling thread to the registry. Registration is serialized with a
   collection's stop-flag transition, so a new mutator can never start between
   the registry snapshot and the trace. */
static void tn_gc_register(tn_gc_thread* t, void* stack_bottom) {
    t->stack_bottom = (char*)stack_bottom;
    t->saved_sp = 0;
    t->next = 0;
    t->blocked = 0;
    for (;;) {
        tn_gc_registry_lock();
        if (!atomic_load_explicit(&tn_gc_stop, memory_order_acquire)) break;
        tn_gc_unlock(&tn_gc_reg_lock);
        tn_gc_wait_stop(0);
    }
    t->next = tn_gc_threads;
    tn_gc_threads = t;
    tn_gc_self = t;
    tn_gc_stack_bottom = stack_bottom;
    tn_gc_unlock(&tn_gc_reg_lock);
}

/* Removes the calling thread from the registry. Parks first if a collection is
   in progress, so the collector's parked count is always satisfied. */
static void tn_gc_unregister(void) {
    tn_gc_thread* self = tn_gc_self;
    if (!self) return;
    for (;;) {
        tn_gc_safepoint();
        tn_gc_registry_lock();
        if (!atomic_load_explicit(&tn_gc_stop, memory_order_acquire)) break;
        tn_gc_unlock(&tn_gc_reg_lock);
    }
    tn_gc_thread** link = &tn_gc_threads;
    while (*link && *link != self) link = &(*link)->next;
    if (*link) *link = self->next;
    tn_gc_self = 0;
    tn_gc_stack_bottom = 0;
    tn_gc_unlock(&tn_gc_reg_lock);
}

/* Blocking regions (Phase 51 section 2.11). A provider call that may block for an unbounded
   time (a read on a pipe, say) must not hold up a collection started by another thread, and
   the thread must not leave the registry either: its stack still holds roots (the buffer it is
   filling). `TN_GC_BLOCKING(call)` marks the calling thread *blocked* for the duration of `call`:
   a collection does not wait for it (it is not counted among the mutators to park) and scans its
   stack from the recorded stack pointer, which is the lowest address of the frame holding the
   macro, with the callee-saved registers spilled just above it. `call` must not allocate managed
   memory or touch managed state. Entering waits out a collection in progress (the thread is still
   a running mutator then), and leaving waits for the collection to end, because the collector
   may be scanning this stack. A thread that is not registered passes through unchanged. */
static void tn_gc_blocking_begin(char* sp) {
    tn_gc_thread* self = tn_gc_self;
    if (!self) return;
    for (;;) {
        tn_gc_registry_lock();
        if (!atomic_load_explicit(&tn_gc_stop, memory_order_acquire)) {
            self->saved_sp = sp;
            self->blocked = 1;
            tn_gc_unlock(&tn_gc_reg_lock);
            return;
        }
        tn_gc_unlock(&tn_gc_reg_lock);
        tn_gc_safepoint();
    }
}

static void tn_gc_blocking_end(void) {
    tn_gc_thread* self = tn_gc_self;
    if (!self) return;
    for (;;) {
        tn_gc_registry_lock();
        if (!atomic_load_explicit(&tn_gc_stop, memory_order_acquire)) {
            self->blocked = 0;
            tn_gc_unlock(&tn_gc_reg_lock);
            return;
        }
        tn_gc_unlock(&tn_gc_reg_lock);
        tn_gc_wait_stop(0);
    }
}

#if (defined(__GNUC__) || defined(__clang__)) && (defined(__x86_64__) || defined(_M_X64))
#define TN_GC_STACK_POINTER(var) __asm__ volatile("movq %%rsp, %0" : "=r"(var))
#elif (defined(__GNUC__) || defined(__clang__)) && defined(__aarch64__)
#define TN_GC_STACK_POINTER(var) __asm__ volatile("mov %0, sp" : "=r"(var))
#else
#define TN_GC_STACK_POINTER(var) do { char tn_sp_probe; (var) = &tn_sp_probe; } while (0)
#endif
#define TN_GC_BLOCKING(call)                                              \
    do {                                                                  \
        void* tn_bregs[TN_GC_SPILL_WORDS];                                \
        char* tn_bsp;                                                     \
        TN_GC_SPILL_CALLEE_SAVED(tn_bregs);                               \
        TN_GC_STACK_POINTER(tn_bsp);                                      \
        tn_gc_blocking_begin(tn_bsp);                                     \
        call;                                                             \
        tn_gc_blocking_end();                                             \
    } while (0)

/* Global roots (Phase 18 §5.3/P18.3.u5, A18-03). Program storage is neither on
   the stack nor on the managed heap, so a heap value reachable only from a
   global (or a local `static let`) would be swept. Each traced piece of storage
   registers once from generated `main` with the address of the storage, its
   size, and an optional precise descriptor: with a descriptor its managed slots
   are traced, without one the bytes are scanned conservatively (a false
   positive only over-retains, P18.6.4). Registration happens before the first
   allocation and never removes; a program's roots live as long as the process. */
typedef struct tn_gc_root {
    void* slot;
    size_t size;
    void* desc;
    struct tn_gc_root* next;
} tn_gc_root;

static tn_gc_root* tn_gc_roots = 0;

/* Owned task storage is stable and zeroed before registration. The list lock
   synchronizes registration/removal with STW tracing, never with user Drop. */
static tn_async_root* tn_async_roots;
static atomic_flag tn_async_roots_lock = ATOMIC_FLAG_INIT;
static void tn_async_root_add(tn_async_root* r) {
    tn_gc_lock(&tn_async_roots_lock);
    r->next = tn_async_roots;
    tn_async_roots = r;
    tn_gc_unlock(&tn_async_roots_lock);
}
static void tn_async_root_remove(tn_async_root* r) {
    tn_gc_lock(&tn_async_roots_lock);
    tn_async_root** link = &tn_async_roots;
    while (*link && *link != r) link = &(*link)->next;
    if (!*link) tn_alloc_abort("missing async root");
    *link = r->next;
    tn_gc_unlock(&tn_async_roots_lock);
}
/* Descriptor slots can be packed: copy to an aligned slot for the canonical
   marker, rather than dereferencing an unaligned void**. */
static void tn_async_mark_slot(void* slot) {
    void* value;
    memcpy(&value, slot, sizeof(value));
    tn_gc_mark_slot(&value);
}

/* Pin table (Phase 53 section 2.18 item 9). A foreign holder of a managed object
   (a Public ABI host holding an interface pair) keeps it alive by pinning it: a
   counted multiset of objects that are roots of the collector. */
typedef struct tn_gc_pin_entry {
    void* ptr;
    size_t count;
} tn_gc_pin_entry;

static tn_gc_pin_entry* tn_gc_pins = 0;
static size_t tn_gc_pin_len = 0;
static size_t tn_gc_pin_cap = 0;
static atomic_flag tn_gc_pin_lock = ATOMIC_FLAG_INIT;

/* Region blocks are conservative GC roots (A21-03): a managed pointer stored
   in a region structure must keep its target alive. `next` is the per-region
   chain freed at exit; `all_prev`/`all_next` link every live block into the
   global list the collector scans. */
typedef struct tn_rnode {
    void* raw;
    void* payload;
    size_t size;
    struct tn_rnode* next;
    struct tn_rnode* all_prev;
    struct tn_rnode* all_next;
} tn_rnode;
typedef struct tn_region { struct tn_region* prev; tn_rnode* nodes; } tn_region;

static _Thread_local tn_region* tn_current_region = 0;
static tn_rnode* tn_region_blocks = 0;
static atomic_flag tn_region_lock = ATOMIC_FLAG_INIT;

/* CR-runtime-c-07: one arena-allocation path for every backend entry point.
   Both `tn_gc_alloc_desc` (which some call sites use directly) and the
   region-aware wrapper route here while a region is active, so ownership
   inside `region { }` no longer depends on which backend line emitted the
   allocation. The payload is zeroed before the block becomes visible (the GC
   conservatively scans live region blocks, A21-03), matching the GC path. */
static void* tn_gc_alloc_arena(size_t size, size_t align) {
    TN_COUNT_ALLOC();
    if (size == 0) size = 1;
    if (align < 1) align = 1;
    tn_gc_safepoint();
    void* raw = malloc(tn_alloc_total(size, align, 0));
    if (!raw) tn_alloc_abort("out of memory");
    void* p = tn_align_ptr(raw, align);
    memset(p, 0, size);
    tn_rnode* n = (tn_rnode*)malloc(sizeof(tn_rnode));
    if (!n) tn_alloc_abort("out of memory");
    n->raw = raw;
    n->payload = p;
    n->size = size;
    n->next = tn_current_region->nodes;
    tn_current_region->nodes = n;
    tn_gc_lock(&tn_region_lock);
    n->all_prev = 0;
    n->all_next = tn_region_blocks;
    if (tn_region_blocks) tn_region_blocks->all_prev = n;
    tn_region_blocks = n;
    tn_gc_unlock(&tn_region_lock);
    return p;
}

/* Traces and sweeps. Preconditions: the calling thread is the only collector,
   `tn_gc_stop` is set, all other registered mutators are parked, and
   `tn_gc_heap_lock` is held. */
static void tn_gc_mark_and_sweep(void) {
    /* A18-01: spill the collector's own callee-saved registers into this frame
       before `&local` is taken, so the scan of the collector's stack also sees
       the roots that live only in its registers. */
    void* regs[TN_GC_SPILL_WORDS];
    TN_GC_SPILL_CALLEE_SAVED(regs);
    int64_t start = tn_gc_profile ? tn_clock_monotonic_ns() : 0;
    /* A18-05: index the objects once for this collection. If the allocation
       fails, the linear lookup is used instead (slower, same result). */
    size_t n = tn_gc_objects_len;
    if (!tn_gc_build_pages(n)) {
        tn_gc_index = tn_gc_build_index(n);
        tn_gc_index_len = tn_gc_index ? n : 0;
    } else if (tn_gc_profile) {
        ++tn_gc_page_cycles;
    }
    int64_t indexed = tn_gc_profile ? tn_clock_monotonic_ns() : 0;
    tn_gc_thread* self = tn_gc_self;
    char local;
    char* sp = &local;
    if ((char*)regs < sp) sp = (char*)regs;
    /* CR-runtime-c-05: scan the collecting thread's own stack only when it is a
       registered mutator, and against its own `stack_bottom` (a secondary
       thread's collector is not the main thread). An unregistered collector has
       no managed roots of its own. */
    if (self && self->stack_bottom && sp < (char*)self->stack_bottom)
        tn_gc_scan(sp, (char*)self->stack_bottom);
    for (tn_gc_thread* t = tn_gc_threads; t; t = t->next) {
        if (t == self) continue;
        if (t->saved_sp && t->stack_bottom && t->saved_sp < t->stack_bottom)
            tn_gc_scan(t->saved_sp, t->stack_bottom);
    }
    /* Phase 53: every pinned object is a root. */
    tn_gc_lock(&tn_gc_pin_lock);
    for (size_t i = 0; i < tn_gc_pin_len; i++) tn_gc_mark(tn_gc_pins[i].ptr);
    tn_gc_unlock(&tn_gc_pin_lock);
    /* A18-03: trace every registered global/static root. */
    for (tn_gc_root* r = tn_gc_roots; r; r = r->next) {
        if (r->desc) {
            tn_typedesc* d = (tn_typedesc*)r->desc;
            if (d->trace) {
                d->trace(r->slot, r->size, tn_gc_mark_slot);
                continue;
            }
        }
        tn_gc_scan((char*)r->slot, (char*)r->slot + r->size);
    }
    tn_gc_lock(&tn_async_roots_lock);
    for (tn_async_root* r = tn_async_roots; r; r = r->next) {
        tn_typedesc* d = (tn_typedesc*)r->desc;
        if (d && d->trace) d->trace(r->slot, r->size, tn_async_mark_slot);
        else tn_gc_scan((char*)r->slot, (char*)r->slot + r->size);
    }
    tn_gc_unlock(&tn_async_roots_lock);
    /* A21-03: every live region block is a conservative root. The blocks are
       not GC objects, so their payloads are scanned here; a managed object
       referenced only from a region structure would otherwise be swept while
       the region still holds the pointer. */
    tn_gc_lock(&tn_region_lock);
    for (tn_rnode* n = tn_region_blocks; n; n = n->all_next)
        tn_gc_scan((char*)n->payload, (char*)n->payload + n->size);
    tn_gc_unlock(&tn_region_lock);
    int64_t rooted = tn_gc_profile ? tn_clock_monotonic_ns() : 0;
    tn_gc_drain();
    int64_t drained = tn_gc_profile ? tn_clock_monotonic_ns() : 0;
    size_t survivors = 0;
    tn_gcobj** link = &tn_gc_objects;
    while (*link) {
        tn_gcobj* o = *link;
        if (o->mark) {
            o->mark = 0;
            ++survivors;
            link = &o->next;
        } else {
            *link = o->next;
            atomic_fetch_sub_explicit(&tn_gc_bytes, o->size, memory_order_relaxed);
            if (o->fin) tn_proxy_swept(o->payload);
            free(o);
        }
    }
    tn_gc_objects_len = survivors;
    tn_gc_release_pages();
    free(tn_gc_index);
    tn_gc_index = 0;
    tn_gc_index_len = 0;
    if (tn_gc_profile) {
        int64_t swept = tn_clock_monotonic_ns();
        tn_gc_index_ns += indexed - start;
        tn_gc_roots_ns += rooted - indexed;
        tn_gc_drain_ns += drained - rooted;
        tn_gc_sweep_ns += swept - drained;
    }
    /* A18-05 pacing: the next collection waits until the heap doubles from its
       live size. A pinned TN_GC_THRESHOLD keeps its fixed trigger. */
    size_t live = atomic_load_explicit(&tn_gc_bytes, memory_order_relaxed);
    size_t next = tn_gc_min_threshold;
    if (!tn_gc_threshold_pinned && live > next / 2) next = live * 2;
    atomic_store_explicit(&tn_gc_threshold, next, memory_order_relaxed);
}

/* The current allocation-triggered collection threshold (A18-04/A18-05):
   the adaptive pacing sets it to twice the live size after a sweep unless
   TN_GC_THRESHOLD pins it. */
size_t tn_gc_threshold_bytes(void) {
    return atomic_load_explicit(&tn_gc_threshold, memory_order_relaxed);
}

/* The number of live managed objects, for tests and diagnostics (A18-06).
   Locks the heap so the count is a consistent snapshot. */
size_t tn_gc_object_count(void) {
    tn_gc_lock(&tn_gc_heap_lock);
    size_t n = tn_gc_objects_len;
    tn_gc_unlock(&tn_gc_heap_lock);
    return n;
}

void tn_gc_collect(void) {
    /* Only one collector at a time. A losing thread behaves as a mutator: it
       parks (if a collection is active) and returns. */
    if (atomic_exchange_explicit(&tn_gc_collecting, 1, memory_order_acq_rel)) {
        tn_gc_safepoint();
        return;
    }
    tn_gc_thread* self = tn_gc_self;
    tn_gc_registry_lock();
    int64_t start = tn_gc_profile ? tn_clock_monotonic_ns() : 0;
    atomic_store_explicit(&tn_gc_stop, 1, memory_order_release);
    int count = 0;
    /* A thread in a blocking region is not waited for; its stack is scanned from `saved_sp`. */
    for (tn_gc_thread* t = tn_gc_threads; t; t = t->next) {
        if (!t->blocked) count++;
    }
    tn_gc_unlock(&tn_gc_reg_lock);
    /* Wait for every other registered mutator to park. The heap lock is not
       held here, so a mutator that already passed the stop check can finish its
       allocation and park at its next safepoint. The collector only subtracts
       itself when it is itself registered (CR-runtime-c-05); an unregistered
       collector must wait for every mutator. */
    int others = count - (self ? 1 : 0);
    if (others < 0) others = 0;
    tn_gc_wait_arrivals(others);
    int64_t parked = tn_gc_profile ? tn_clock_monotonic_ns() : 0;
    tn_gc_lock(&tn_gc_heap_lock);
    tn_gc_mark_and_sweep();
    tn_gc_unlock(&tn_gc_heap_lock);
    int64_t traced = tn_gc_profile ? tn_clock_monotonic_ns() : 0;
    tn_gc_restart();
    if (tn_gc_profile) {
        ++tn_gc_cycles;
        tn_gc_sync_ns += parked - start;
        tn_gc_trace_ns += traced - parked;
        tn_gc_resume_ns += tn_clock_monotonic_ns() - traced;
    }
    atomic_store_explicit(&tn_gc_collecting, 0, memory_order_release);
}

/* The main thread's registry record (generated `main` calls `tn_gc_init`). */
static tn_gc_thread tn_gc_main_thread;

void tn_gc_init(void* stack_bottom) {
    tn_gc_stack_bottom = stack_bottom;
    const char* profile = getenv("TN_GC_PROFILE");
    if (!tn_gc_profile && profile && !strcmp(profile, "1")) {
        (void)tn_clock_monotonic_ns();
        tn_gc_profile = 1;
        atexit(tn_gc_report);
    }
    const char* t = getenv("TN_GC_THRESHOLD");
    if (t && *t) {
        long v = strtol(t, 0, 10);
        if (v > 0) {
            tn_gc_min_threshold = (size_t)v;
            tn_gc_threshold_pinned = 1;
            atomic_store_explicit(&tn_gc_threshold, (size_t)v, memory_order_relaxed);
        }
    }
    if (tn_gc_self) {
        tn_gc_stack_bottom = stack_bottom;
    } else {
        tn_gc_register(&tn_gc_main_thread, stack_bottom);
    }
}

/* Registers a global root (Phase 18 §5.3/P18.3.u5, A18-03). Generated `main`
   calls this once per traced global/`static let` before the first allocation:
   `slot` is the storage, `size` its byte length, and `desc` an optional precise
   `tn_typedesc*` (null scans the bytes conservatively). */
void tn_gc_add_root(void* slot, size_t size, void* desc) {
    if (!slot || size == 0) return;
    tn_gc_root* r = (tn_gc_root*)malloc(sizeof(tn_gc_root));
    /* CR-runtime-c-09: a registration failure must not silently drop a root (the
       collector would free a live object); the phase-50 §5.1 policy is to abort. */
    if (!r) tn_alloc_abort("out of memory");
    r->slot = slot;
    r->size = size;
    r->desc = desc;
    r->next = tn_gc_roots;
    tn_gc_roots = r;
}

/* Pins `p` (Phase 53 section 2.18 item 9): the object stays alive until it is
   unpinned as many times as it was pinned. */
void tn_gc_pin(void* p) {
    if (!p) return;
    tn_gc_lock(&tn_gc_pin_lock);
    for (size_t i = 0; i < tn_gc_pin_len; i++) {
        if (tn_gc_pins[i].ptr == p) {
            tn_gc_pins[i].count++;
            tn_gc_unlock(&tn_gc_pin_lock);
            return;
        }
    }
    if (tn_gc_pin_len == tn_gc_pin_cap) {
        size_t cap = tn_gc_pin_cap ? tn_gc_pin_cap * 2 : 16;
        tn_gc_pin_entry* grown = (tn_gc_pin_entry*)realloc(tn_gc_pins, cap * sizeof(tn_gc_pin_entry));
        if (!grown) tn_alloc_abort("out of memory");
        tn_gc_pins = grown;
        tn_gc_pin_cap = cap;
    }
    tn_gc_pins[tn_gc_pin_len].ptr = p;
    tn_gc_pins[tn_gc_pin_len].count = 1;
    tn_gc_pin_len++;
    tn_gc_unlock(&tn_gc_pin_lock);
}

/* Releases one pin of `p`; an object that was never pinned is ignored. */
void tn_gc_unpin(void* p) {
    if (!p) return;
    tn_gc_lock(&tn_gc_pin_lock);
    for (size_t i = 0; i < tn_gc_pin_len; i++) {
        if (tn_gc_pins[i].ptr == p) {
            if (--tn_gc_pins[i].count == 0) tn_gc_pins[i] = tn_gc_pins[--tn_gc_pin_len];
            break;
        }
    }
    tn_gc_unlock(&tn_gc_pin_lock);
}

/* Registers the calling (non-main) thread. `stack_bottom` must be the address
   of a local in the thread's outermost frame; all frames below it are scanned
   conservatively. */
void tn_gc_thread_enter(void* stack_bottom) {
    tn_gc_thread* t = (tn_gc_thread*)malloc(sizeof(tn_gc_thread));
    /* CR-runtime-c-09: an unregistered mutator is invisible to the collector, so
       a failed registration aborts instead of returning silently. */
    if (!t) tn_alloc_abort("out of memory");
    tn_gc_register(t, stack_bottom);
}

/* Unregisters the calling thread and releases its registry record. Must be
   called before the thread blocks without reaching a safepoint. */
void tn_gc_thread_exit(void) {
    tn_gc_thread* t = tn_gc_self;
    if (!t) return;
    tn_gc_unregister();
    if (t != &tn_gc_main_thread) free(t);
}
#else
/* Phase 18 §13 item 2: no registry, no stack scan, no rendezvous under
   `TN_NO_GC`. The shared parallel/channel code still reaches these entry
   points, so they are no-ops instead of removals. */
static void tn_gc_safepoint(void) { }
static void tn_async_root_add(tn_async_root* r) { (void)r; }
static void tn_async_root_remove(tn_async_root* r) { (void)r; }
/* No collector, so a blocking region is just the call. */
#define TN_GC_BLOCKING(call) do { call; } while (0)
void tn_gc_thread_enter(void* stack_bottom) { (void)stack_bottom; }
void tn_gc_thread_exit(void) { }
void tn_gc_collect(void) { tn_no_gc_abort(); }
void tn_gc_pin(void* p) { (void)p; tn_no_gc_abort(); }
void tn_gc_unpin(void* p) { (void)p; tn_no_gc_abort(); }
void tn_gc_add_root(void* slot, size_t size, void* desc) {
    (void)slot;
    (void)size;
    (void)desc;
    tn_no_gc_abort();
}
size_t tn_gc_threshold_bytes(void) { return 0; }
size_t tn_gc_object_count(void) { return 0; }
#endif

/* Phase 53 section 2.24: a host object handed to the library by `move`. The proxy is a
   managed object `{ context, vtable, flags, release }`; `flags` bit 0 means "released or not
   owned". The library hands the object back with its `release` method, which sets the bit
   and calls the host once. A proxy that dies unreleased is queued by the sweep (copying
   the context and the release function out before the memory is freed) and the host
   release runs later, outside the collection, at the next boundary entry or at an
   explicit `tn_public_drain_leaks_v1` call. No host code ever runs inside the sweep. */
typedef struct tn_leak {
    void* ctx;
    void (*release)(void*);
    struct tn_leak* next;
} tn_leak;

static tn_leak* tn_leaks = 0;
static atomic_flag tn_leak_lock = ATOMIC_FLAG_INIT;
static atomic_int tn_leak_pending = 0;

/* Phase 53 section 2.25: the release policy. Policy 0 (deferred, the default) lets the
   collector decide when an unreleased proxy dies, so the host release of a leaked object
   runs at a time the program does not control. Policy 1 (owned) pins every new proxy and
   records it in a registry: the collector never reclaims it, so the host release runs
   only from the library's own `release`, or from `tn_public_shutdown_v1`, newest first.
   The policy applies to proxies created after the switch. */
typedef struct tn_live {
    void** proxy;
    struct tn_live* next;
} tn_live;

static tn_live* tn_lives = 0;
static size_t tn_live_n = 0;
static size_t tn_live_prune_at = 64;
static atomic_flag tn_live_lock = ATOMIC_FLAG_INIT;
static atomic_int tn_public_policy = 0;
static int64_t tn_leak_count = 0;

static int tn_proxy_released(void** p) {
    return (int)(__atomic_load_n((int64_t*)(p + 2), __ATOMIC_ACQUIRE) & 1);
}

/* Drops the registry entries whose object was released, giving the pin back. */
static void tn_proxy_prune(void) {
    tn_live* dead = 0;
    tn_gc_lock(&tn_live_lock);
    tn_live** link = &tn_lives;
    while (*link) {
        tn_live* n = *link;
        if (tn_proxy_released(n->proxy)) {
            *link = n->next;
            n->next = dead;
            dead = n;
            tn_live_n--;
        } else {
            link = &n->next;
        }
    }
    tn_live_prune_at = tn_live_n * 2 < 64 ? 64 : tn_live_n * 2;
    tn_gc_unlock(&tn_live_lock);
    while (dead) {
        tn_live* n = dead;
        dead = n->next;
#ifndef TN_NO_GC
        tn_gc_unpin(n->proxy);
#endif
        free(n);
    }
}

static void tn_proxy_register(void** p) {
    tn_live* n = (tn_live*)malloc(sizeof(tn_live));
    /* Out of memory degrades this proxy to the deferred policy instead of aborting. */
    if (!n) return;
#ifndef TN_NO_GC
    tn_gc_pin(p);
#endif
    n->proxy = p;
    tn_gc_lock(&tn_live_lock);
    n->next = tn_lives;
    tn_lives = n;
    tn_live_n++;
    int prune = tn_live_n >= tn_live_prune_at;
    tn_gc_unlock(&tn_live_lock);
    if (prune) tn_proxy_prune();
}

void* tn_public_proxy_new(void* ctx, void* vtable, void* release) {
#ifdef TN_NO_GC
    void** p = (void**)tn_system_alloc(4 * sizeof(void*), sizeof(void*));
    if (!p) tn_alloc_abort("out of memory");
    memset(p, 0, 4 * sizeof(void*));
#else
    void** p = (void**)tn_gc_alloc_gc_ex(4 * sizeof(void*), sizeof(void*), 0, 1);
#endif
    p[0] = ctx;
    p[1] = vtable;
    p[3] = release;
    if (atomic_load_explicit(&tn_public_policy, memory_order_acquire) == 1) tn_proxy_register(p);
    return p;
}

/* 0 and 1 are the policies; anything else changes nothing and answers -1. Answers the
   previous policy. */
int32_t tn_public_set_policy(int32_t policy) {
    if (policy != 0 && policy != 1) return -1;
    return (int32_t)atomic_exchange_explicit(&tn_public_policy, policy, memory_order_acq_rel);
}

/* Objects handed to the library and not yet given back: the owned registry's unreleased
   entries plus the queued leaks. */
int64_t tn_public_pending(void) {
    int64_t n = 0;
    tn_gc_lock(&tn_leak_lock);
    n += tn_leak_count;
    tn_gc_unlock(&tn_leak_lock);
    tn_gc_lock(&tn_live_lock);
    for (tn_live* e = tn_lives; e; e = e->next)
        if (!tn_proxy_released(e->proxy)) n++;
    tn_gc_unlock(&tn_live_lock);
    return n;
}

static void tn_proxy_swept(void* payload) {
    void** p = (void**)payload;
    int64_t old = __atomic_fetch_or((int64_t*)(p + 2), 1, __ATOMIC_ACQ_REL);
    if (old & 1) return;
    tn_leak* e = (tn_leak*)malloc(sizeof(tn_leak));
    /* A host object we cannot queue is leaked rather than aborting inside the sweep. */
    if (!e) return;
    e->ctx = p[0];
    e->release = (void (*)(void*))p[3];
    tn_gc_lock(&tn_leak_lock);
    e->next = tn_leaks;
    tn_leaks = e;
    tn_leak_count++;
    tn_gc_unlock(&tn_leak_lock);
    atomic_store_explicit(&tn_leak_pending, 1, memory_order_release);
}

void tn_public_drain_leaks(void) {
    for (;;) {
        tn_gc_lock(&tn_leak_lock);
        tn_leak* e = tn_leaks;
        if (e) {
            tn_leaks = e->next;
            tn_leak_count--;
        } else {
            atomic_store_explicit(&tn_leak_pending, 0, memory_order_release);
        }
        tn_gc_unlock(&tn_leak_lock);
        if (!e) return;
        void* ctx = e->ctx;
        void (*release)(void*) = e->release;
        free(e);
        release(ctx);
    }
}

/* Gives every object still held back to the host: the owned registry newest first, then
   the queued leaks. Each entry is taken off its list before its host release runs, so a
   release that calls back into the library (and registers or releases more) is safe; the
   loop ends when both lists are empty. The library stays usable afterwards. The host
   calls this before it unloads the library: the runtime installs no `DllMain` hook,
   because the loader lock forbids running host code at detach. */
void tn_public_shutdown(void) {
    for (;;) {
        tn_gc_lock(&tn_live_lock);
        tn_live* n = tn_lives;
        if (n) {
            tn_lives = n->next;
            tn_live_n--;
        }
        tn_gc_unlock(&tn_live_lock);
        if (!n) break;
        void** p = n->proxy;
        free(n);
        int64_t old = __atomic_fetch_or((int64_t*)(p + 2), 1, __ATOMIC_ACQ_REL);
        if (!(old & 1)) ((void (*)(void*))p[3])(p[0]);
#ifndef TN_NO_GC
        tn_gc_unpin(p);
#endif
    }
    tn_public_drain_leaks();
}

/* Phase 53 section 2.23: the entry of a public boundary thunk. A library called by a
   foreign host has no generated `main`, so the first entry initializes this runtime
   instance (the stack base is a local of the thunk frame, the outermost library frame;
   the global roots are registered by `init_roots`, which the generated code supplies)
   and every entry from a thread this runtime does not know registers that thread for
   the duration of the call, so the collector scans its stack while it runs library
   code. A thread that is already a registered mutator (the library's own `main`, a
   nested call from library code) is left alone: the answer is 0 and the matching
   `tn_public_leave` does nothing. Registration is released on leave, so a host thread
   that is not inside the library never holds up a collection. */
static atomic_int tn_public_state = 0;

int tn_public_enter(void* bottom, void (*init_roots)(void)) {
#ifdef TN_NO_GC
    /* No registry and no roots under `TN_NO_GC`; a queued host leak is still
       drained at the boundary, because that queue does not need the collector. */
    (void)bottom;
    (void)init_roots;
    if (atomic_load_explicit(&tn_leak_pending, memory_order_acquire)) tn_public_drain_leaks();
    return 0;
#else
    if (tn_gc_self) return 0;
    int expected = 0;
    if (atomic_compare_exchange_strong(&tn_public_state, &expected, 1)) {
        tn_gc_init(bottom);
        if (init_roots) init_roots();
        atomic_store_explicit(&tn_public_state, 2, memory_order_release);
    } else {
        while (atomic_load_explicit(&tn_public_state, memory_order_acquire) != 2)
            tn_gc_cpu_relax();
        tn_gc_thread_enter(bottom);
    }
    if (atomic_load_explicit(&tn_leak_pending, memory_order_acquire)) tn_public_drain_leaks();
    return 1;
#endif
}

void tn_public_leave(int entered) {
    if (entered) tn_gc_thread_exit();
}

#ifndef TN_NO_GC
/* Allocates `size` bytes aligned to at least `align` (design §27–§28), with an
   optional precise type descriptor. The header sits at the malloc base; the
   payload is aligned inside the block. */
/* The GC-heap allocation body. Reached only when no region is active; see the
   dispatcher below (CR-runtime-c-07). */
static void tn_proxy_swept(void* payload);

static void* tn_gc_alloc_gc_ex(size_t size, size_t align, void* desc, unsigned char fin);

static void* tn_gc_alloc_gc(size_t size, size_t align, void* desc) {
    return tn_gc_alloc_gc_ex(size, align, desc, 0);
}

static void* tn_gc_alloc_gc_ex(size_t size, size_t align, void* desc, unsigned char fin) {
    TN_COUNT_ALLOC();
    tn_gc_safepoint();
    if (atomic_load_explicit(&tn_gc_bytes, memory_order_relaxed) + size >
        atomic_load_explicit(&tn_gc_threshold, memory_order_relaxed))
        tn_gc_collect();
    /* This block is private until linked. Keep malloc and zeroing out of
       the global critical section. No safepoint between allocating the
       block and publishing the fully initialized object. */
    size_t total = tn_alloc_total(size, align, sizeof(tn_gcobj));
    tn_gcobj* o = (tn_gcobj*)malloc(total);
    if (!o) tn_alloc_abort("out of memory");
    o->mark = 0;
    o->fin = fin;
    o->size = size;
    o->desc = desc;
    void* payload = tn_align_ptr((char*)(o + 1), align);
    o->payload = payload;
    /* CR-runtime-c-02: zero before publishing. A collector that observes the
       object must never trace an uninitialised payload (stale heap words would
       be mistaken for pointers). */
    memset(payload, 0, size);
    tn_gc_lock(&tn_gc_heap_lock);
    o->next = tn_gc_objects;
    tn_gc_objects = o;
    ++tn_gc_objects_len;
    atomic_fetch_add_explicit(&tn_gc_bytes, size, memory_order_relaxed);
    tn_gc_unlock(&tn_gc_heap_lock);
    return payload;
}

/* The public allocation entry both backends emit. Inside a region it is
   arena-owned, whichever symbol the call site used (CR-runtime-c-07). */
void* tn_gc_alloc_desc(size_t size, size_t align, void* desc) {
    if (align < 1) align = 1;
    if (!tn_align_is_pow2(align)) tn_alloc_ice("alignment is not a power of two");
    if (tn_current_region) return tn_gc_alloc_arena(size, align);
    return tn_gc_alloc_gc(size, align, desc);
}

/* Explicit managed allocation (`tn_gc_alloc`) always targets the GC heap, even
   inside a region: it is the harness/API spelling for "a managed object", and
   A21-03 needs a GC object that a region block can reference. Codegen uses
   `tn_alloc_desc`/`tn_gc_alloc_desc`, which ARE region-aware
   (CR-runtime-c-07). */
void* tn_gc_alloc(size_t size, size_t align) {
    if (align < 1) align = 1;
    if (!tn_align_is_pow2(align)) tn_alloc_ice("alignment is not a power of two");
    return tn_gc_alloc_gc(size, align, 0);
}

void tn_region_enter(void) {
    tn_region* r = (tn_region*)malloc(sizeof(tn_region));
    if (!r) tn_alloc_abort("out of memory");
    r->prev = tn_current_region;
    r->nodes = 0;
    tn_current_region = r;
}

void tn_region_exit(void) {
    tn_region* r = tn_current_region;
    if (!r) return;
    tn_current_region = r->prev;
    tn_rnode* n = r->nodes;
    while (n) {
        tn_rnode* next = n->next;
        tn_gc_lock(&tn_region_lock);
        if (n->all_prev) {
            n->all_prev->all_next = n->all_next;
        } else {
            tn_region_blocks = n->all_next;
        }
        if (n->all_next) n->all_next->all_prev = n->all_prev;
        tn_gc_unlock(&tn_region_lock);
        free(n->raw);
        free(n);
        n = next;
    }
    free(r);
}

/* The number of live region blocks, across the process (A21-06): a test can
   assert that `tn_region_exit` freed every block of the region it leaves while
   an outer region keeps its own. */
size_t tn_region_block_count(void) {
    tn_gc_lock(&tn_region_lock);
    size_t n = 0;
    for (tn_rnode* node = tn_region_blocks; node; node = node->all_next) n++;
    tn_gc_unlock(&tn_region_lock);
    return n;
}
#else
/* Phase 18 §13 item 4: the collector-backed entry points are backstops under
   `TN_NO_GC`; valid programs reach the system-backed entries instead. A
   `region { }` block still costs nothing, because Phase 20 §13 item 7 makes
   every allocation inside it a diagnosed allocation, not an arena grant. */
void* tn_gc_alloc_desc(size_t size, size_t align, void* desc) {
    (void)size;
    (void)align;
    (void)desc;
    tn_no_gc_abort();
    return 0;
}
void* tn_gc_alloc(size_t size, size_t align) {
    (void)size;
    (void)align;
    tn_no_gc_abort();
    return 0;
}
void tn_region_enter(void) { }
void tn_region_exit(void) { }
size_t tn_region_block_count(void) { return 0; }
#endif

/* --- Parallel regions (Phase 47 increment B, design §43/§46) ----------------
   The runtime owns a parallel region's worker slot. v1 is the design §46
   single-thread fallback: the lowering keeps the region's nodes inline in the
   caller and runs them in canonical order, so `enter` grants one slot and
   `exit` is the region's implicit join. A larger request is granted as one
   slot rather than dispatched — concurrent dispatch arrives with the worker
   pool, which must also carry the node plan (the canonical nodes and their
   DAG edges), and a plan without edges cannot schedule. The frame is
   thread-local and stacks, because a region's nodes belong to the nearest
   enclosing region (design §42). */
typedef struct tn_parallel_frame {
    struct tn_parallel_frame* prev;
    int64_t slot;
} tn_parallel_frame;

static _Thread_local tn_parallel_frame* tn_parallel_current = 0;

/* The pool's reported capacity, defined with the dispatch primitive below: the
   region grant needs it, and one is what an unconfigured runtime reports. */
int64_t tn_parallel_capacity(void);
void tn_parallel_ensure_backend(void);

void tn_parallel_region_enter(int64_t workers) {
    tn_parallel_ensure_backend();
    tn_parallel_frame* f = (tn_parallel_frame*)malloc(sizeof(tn_parallel_frame));
    /* CR-runtime-c-09: this used to dereference `f` unchecked. */
    if (!f) tn_alloc_abort("out of memory");
    int64_t granted = workers < 1 ? 1 : workers; /* a region always has a slot */
    int64_t capacity = tn_parallel_capacity();
    /* Design §5: `workers` is a *desired maximum*, so the grant is what the platform
       can actually provide — one until a hosted backend installs a real capacity. */
    if (granted > capacity) granted = capacity;
    if (granted < 1) granted = 1;
    f->prev = tn_parallel_current;
    f->slot = granted;
    tn_parallel_current = f;
}

void tn_parallel_region_exit(void) {
    tn_parallel_frame* f = tn_parallel_current;
    if (!f) return;
    tn_parallel_current = f->prev;
    free(f);
}

/* The granted worker slot of the innermost active region, or -1 when no region
   is active. Observability for the runtime tests and increment J's tooling. */
int64_t tn_parallel_active_slot(void) {
    return tn_parallel_current ? tn_parallel_current->slot : -1;
}

/* --- The worker pool's dispatch primitive (Phase 47 increment I, design §44–§46) ----
   The runtime owns the *algorithm* — how a range is chunked and joined — while the
   platform owns thread creation, because a freestanding runtime has no thread
   prerequisite: design §44 keeps threading *availability* a target property and §9 keeps
   the executor on the library/runtime boundary. A hosted layer (or a test) installs a
   backend once; until one is installed the capacity is one, so a range runs entirely on
   the calling thread — design §46's single-slot fallback, which is a legal execution of
   every region, and the reason wiring this in cannot change a result by itself.
   `workers` is a desired maximum, not a promise: the grant is `min(capacity, chunks)`,
   and a chunk is `grainsize` iterations unless the range is shorter. A helper is
   entered into the GC for the duration of its chunks (design §1's per-thread roots), so
   a collection may run while helpers mutate. A slice the platform cannot start is run
   here instead, so a failed spawn degrades to fewer workers rather than to lost work
   (design §45 makes placement best effort unless `require`). */
typedef void (*tn_parallel_body)(void* env, int64_t index);
typedef int (*tn_parallel_spawn_fn)(void* (*entry)(void*), void* arg, void** handle);
typedef void (*tn_parallel_join_fn)(void* handle);

static tn_parallel_spawn_fn tn_parallel_spawn = 0;
static tn_parallel_join_fn tn_parallel_join = 0;
static int64_t tn_parallel_granted = 1;
/* Set by an explicit backend installation and by the hosted default below, so whichever
   happens first wins. */
static int tn_parallel_installed = 0;

/* Installs the platform's thread backend and the capacity it reports. Call once,
   before any region runs. A capacity below one stays one: a region always has a slot. */
void tn_parallel_set_backend(tn_parallel_spawn_fn spawn, tn_parallel_join_fn join, int64_t capacity) {
    tn_parallel_spawn = spawn;
    tn_parallel_join = join;
    tn_parallel_granted = capacity < 1 ? 1 : capacity;
    tn_parallel_installed = 1;
}

int64_t tn_parallel_capacity(void) { return tn_parallel_granted; }

/* --- The dynamic-library provider (Phase 53 section 2.22) ----------------------
   A loaded library stays resident for the life of the process (section 2.1): there is
   no close. `tn_dl_check` validates the one descriptor image `tn_public_descriptor_v1`
   (section 2.21 item 4) and answers a `LoadError` code; the standard library maps the
   codes. Every read of the image is a byte load, so alignment is not assumed. */
#if defined(_WIN32)
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#elif defined(__unix__) || defined(__APPLE__)
#include <dlfcn.h>
#endif

static char* tn_dl_cstr(uint64_t addr, uint64_t len) {
    char* s = (char*)malloc((size_t)len + 1);
    if (!s) return 0;
    memcpy(s, (const void*)(uintptr_t)addr, (size_t)len);
    s[len] = 0;
    return s;
}

static void* tn_dl_find(void* handle, const char* name) {
#if defined(_WIN32)
    return (void*)GetProcAddress((HMODULE)handle, name);
#elif defined(__unix__) || defined(__APPLE__)
    return dlsym(handle, name);
#else
    (void)handle; (void)name;
    return 0;
#endif
}

uint64_t tn_dl_open(uint64_t path, uint64_t len) {
    char* p = tn_dl_cstr(path, len);
    if (!p) return 0;
#if defined(_WIN32)
    void* h = (void*)LoadLibraryA(p);
#elif defined(__unix__) || defined(__APPLE__)
    void* h = dlopen(p, RTLD_NOW | RTLD_LOCAL);
#else
    void* h = 0;
#endif
    free(p);
    return (uint64_t)(uintptr_t)h;
}

uint64_t tn_dl_symbol(uint64_t handle, uint64_t name, uint64_t len) {
    char* s = tn_dl_cstr(name, len);
    if (!s) return 0;
    void* p = tn_dl_find((void*)(uintptr_t)handle, s);
    free(s);
    return (uint64_t)(uintptr_t)p;
}

static uint32_t tn_dl_u32(const unsigned char* p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static uint64_t tn_dl_u64(const unsigned char* p) {
    return (uint64_t)tn_dl_u32(p) | ((uint64_t)tn_dl_u32(p + 4) << 32);
}

static uint64_t tn_dl_fnv(const unsigned char* p, uint64_t n) {
    uint64_t h = 0xcbf29ce484222325ULL;
    for (uint64_t i = 0; i < n; i++) {
        h ^= p[i];
        h *= 0x100000001b3ULL;
    }
    return h;
}

/* 0 ok; 1 MissingDescriptor; 2 UnsupportedDescriptorVersion; 3 FamilyMismatch;
   4 MajorMismatch; 5 TargetMismatch; 6 SignatureMismatch; 7 Corrupt. The structural
   checks (magic, sizes, the fingerprint of the stored text) come right after the
   version, because the layout is only defined for a version this loader knows; then the
   identity checks run in the order of section 2.16 item 4. A zero `fingerprint` skips
   the signature comparison. */
int64_t tn_dl_check(uint64_t handle, uint64_t family, uint64_t family_len, uint64_t major, uint64_t fingerprint) {
    const unsigned char* d = (const unsigned char*)tn_dl_find((void*)(uintptr_t)handle, "tn_public_descriptor_v1");
    if (!d) return 1;
    if (tn_dl_u32(d) != 0x44504E54u) return 7;
    if (tn_dl_u32(d + 4) != 1u) return 2;
    uint32_t total = tn_dl_u32(d + 8);
    uint32_t fl = tn_dl_u32(d + 36), tl = tn_dl_u32(d + 40), xl = tn_dl_u32(d + 44);
    if (total < 48u || (uint64_t)48 + fl + tl + xl != total) return 7;
    if (tn_dl_fnv(d + 48 + fl + tl, xl) != tn_dl_u64(d + 24)) return 7;
    if (fl != family_len || memcmp(d + 48, (const void*)(uintptr_t)family, fl) != 0) return 3;
    if (tn_dl_u64(d + 16) != major) return 4;
    {
        const char* arch = "unknown";
#if defined(__x86_64__) || defined(_M_X64)
        arch = "x86_64";
#elif defined(__aarch64__) || defined(_M_ARM64)
        arch = "aarch64";
#endif
        char expected[64];
        snprintf(expected, sizeof expected, "%s little %u", arch, (unsigned)(sizeof(void*) * 8));
        if (tl != strlen(expected) || memcmp(d + 48 + fl, expected, tl) != 0) return 5;
    }
    if (fingerprint != 0 && tn_dl_u64(d + 24) != fingerprint) return 6;
    return 0;
}

/* Phase 53 section 2.26: the typed member lookup. `req` is the canonical text a host
   requires of one member (the definitions its signature reaches, then its `fn` line);
   every line of it must appear as a whole line of the library's canonical text. Answers
   the address of the member's thunk, 0 when the library declares no such member, -1 when a
   required line is missing or different (`SignatureMismatch`) and -2 when the library
   has no valid descriptor. The symbol is `tn_public.<family>.<major>.<name>`, built from
   the descriptor, so the host never spells the family twice. */
int64_t tn_dl_member(uint64_t handle, uint64_t name, uint64_t name_len, uint64_t req, uint64_t req_len) {
    const unsigned char* d = (const unsigned char*)tn_dl_find((void*)(uintptr_t)handle, "tn_public_descriptor_v1");
    if (!d || tn_dl_u32(d) != 0x44504E54u || tn_dl_u32(d + 4) != 1u) return -2;
    uint32_t total = tn_dl_u32(d + 8);
    uint32_t fl = tn_dl_u32(d + 36), tl = tn_dl_u32(d + 40), xl = tn_dl_u32(d + 44);
    if (total < 48u || (uint64_t)48 + fl + tl + xl != total) return -2;
    const char* text = (const char*)(d + 48 + fl + tl);
    const char* want = (const char*)(uintptr_t)req;
    /* A name the library does not declare at all is not a signature mismatch. */
    {
        int declared = 0;
        uint64_t a = 0;
        while (a < xl && !declared) {
            uint64_t b = a;
            while (b < xl && text[b] != '\n') b++;
            if (b - a > 4 + name_len && memcmp(text + a, "fn ", 3) == 0 &&
                memcmp(text + a + 3, (const void*)(uintptr_t)name, (size_t)name_len) == 0 &&
                text[a + 3 + name_len] == '(')
                declared = 1;
            a = b + 1;
        }
        if (!declared) return 0;
    }
    uint64_t i = 0;
    while (i < req_len) {
        uint64_t j = i;
        while (j < req_len && want[j] != '\n') j++;
        uint64_t n = j - i;
        int found = 0;
        uint64_t a = 0;
        while (a < xl && !found) {
            uint64_t b = a;
            while (b < xl && text[b] != '\n') b++;
            if (n >= 4 && want[i] == 'f' && want[i + 3] == (char)1) {
                /* "fn \1<signature>": the member's name stands where \1 is. */
                uint64_t rest = n - 4;
                if (b - a == 3 + name_len + rest && memcmp(text + a, "fn ", 3) == 0 &&
                    memcmp(text + a + 3, (const void*)(uintptr_t)name, (size_t)name_len) == 0 &&
                    memcmp(text + a + 3 + name_len, want + i + 4, (size_t)rest) == 0)
                    found = 1;
            } else if (b - a == n && memcmp(text + a, want + i, (size_t)n) == 0) {
                found = 1;
            }
            a = b + 1;
        }
        if (n > 0 && !found) return -1;
        i = j + 1;
    }
    char* sym = (char*)malloc((size_t)fl + (size_t)name_len + 48);
    if (!sym) return 0;
    int k = snprintf(sym, (size_t)fl + 48, "tn_public.%.*s.%llu.", (int)fl, (const char*)(d + 48),
                     (unsigned long long)tn_dl_u64(d + 16));
    memcpy(sym + k, (const void*)(uintptr_t)name, (size_t)name_len);
    sym[k + name_len] = 0;
    void* p = tn_dl_find((void*)(uintptr_t)handle, sym);
    free(sym);
    return (int64_t)(uintptr_t)p;
}

/* Section 2.27: binds every member of a struct of public function pointers in one call.
   `spec` is the member table the compiler builds (`<name_len>:<name><text_len>:<text>` per
   field, in declaration order). Answers the address of a fresh buffer that holds the bound
   addresses, which is the layout of a struct of bare pointers (the caller reads the struct
   from it and gives it back with `tn_dl_api_free`), or a negative status: -1 (a member is
   not declared), -2 (a signature differs), -3 (no descriptor or no memory). */
int64_t tn_dl_load_api(uint64_t handle, uint64_t spec, uint64_t spec_len) {
    const char* s = (const char*)(uintptr_t)spec;
    uint64_t count = 0;
    for (uint64_t k = 0; k < spec_len;) {
        uint64_t nl = 0, rl = 0;
        while (k < spec_len && s[k] >= '0' && s[k] <= '9') nl = nl * 10 + (uint64_t)(s[k++] - '0');
        k += 1 + nl;
        while (k < spec_len && s[k] >= '0' && s[k] <= '9') rl = rl * 10 + (uint64_t)(s[k++] - '0');
        k += 1 + rl;
        count++;
    }
    uint64_t* dst = (uint64_t*)malloc((size_t)(count ? count : 1) * 8);
    if (!dst) return -3;
    uint64_t i = 0, n = 0;
    while (i < spec_len) {
        uint64_t nl = 0, rl = 0;
        while (i < spec_len && s[i] >= '0' && s[i] <= '9') nl = nl * 10 + (uint64_t)(s[i++] - '0');
        i++;
        const char* name = s + i;
        i += nl;
        while (i < spec_len && s[i] >= '0' && s[i] <= '9') rl = rl * 10 + (uint64_t)(s[i++] - '0');
        i++;
        const char* req = s + i;
        i += rl;
        int64_t a = tn_dl_member(handle, (uint64_t)(uintptr_t)name, nl, (uint64_t)(uintptr_t)req, rl);
        if (a == -1 || a == -2 || a == 0) {
            free(dst);
            return a == -1 ? -2 : (a == -2 ? -3 : -1);
        }
        dst[n++] = (uint64_t)a;
    }
    return (int64_t)(uintptr_t)dst;
}

void tn_dl_api_free(uint64_t buf) { free((void*)(uintptr_t)buf); }

/* --- The hosted target's thread backend (design §§44–§45) ---------------------
   This build's default executor is the runtime, so the runtime installs the platform's own
   threads rather than leaving concurrency to a provider. A target with no thread API at all
   (neither `_WIN32` nor POSIX, e.g. bare metal or wasm) keeps the capacity of one — design
   §46's single-slot schedule, not a missing feature. The capacity is the processor count
   capped at `TN_PARALLEL_MAX_SLOTS`, and the grant stays `min(request, capacity)` (§5). */
#define TN_PARALLEL_MAX_SLOTS 8

#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
static int tn_host_spawn(void* (*entry)(void*), void* arg, void** handle) {
    HANDLE* h = (HANDLE*)malloc(sizeof(HANDLE));
    /* A failed spawn is reported as 0 (the caller has a fallback); it must not
       dereference the null handle first (CR-runtime-c-09). */
    if (!h) return 0;
    *h = CreateThread(0, 0, (DWORD(WINAPI*)(LPVOID))entry, arg, 0, 0);
    if (!*h) {
        free(h);
        return 0;
    }
    *handle = h;
    return 1;
}
static void tn_host_join(void* handle) {
    HANDLE* h = (HANDLE*)handle;
    WaitForSingleObject(*h, INFINITE);
    CloseHandle(*h);
    free(h);
}
static int64_t tn_host_capacity(void) {
    SYSTEM_INFO info;
    GetSystemInfo(&info);
    return info.dwNumberOfProcessors < 1 ? 1 : (int64_t)info.dwNumberOfProcessors;
}
#elif defined(__unix__) || defined(__APPLE__)
#include <pthread.h>
#include <unistd.h>
static int tn_host_spawn(void* (*entry)(void*), void* arg, void** handle) {
    pthread_t* t = (pthread_t*)malloc(sizeof(pthread_t));
    if (!t) return 0;
    if (pthread_create(t, 0, entry, arg) != 0) {
        free(t);
        return 0;
    }
    *handle = t;
    return 1;
}
static void tn_host_join(void* handle) {
    pthread_t* t = (pthread_t*)handle;
    pthread_join(*t, 0);
    free(t);
}
static int64_t tn_host_capacity(void) {
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    return n < 1 ? 1 : (int64_t)n;
}
#else
static int tn_host_spawn(void* (*entry)(void*), void* arg, void** handle) {
    (void)entry;
    (void)arg;
    (void)handle;
    return 0;
}
static void tn_host_join(void* handle) { (void)handle; }
static int64_t tn_host_capacity(void) { return 1; }
#endif

/* One producer per slot. The owner keeps the callback rooted until join.
   A stream releases its slot before returning from the callback, so the
   next dispatch may arrive while the old call is still unwinding. */
#if defined(_WIN32) || defined(__unix__) || defined(__APPLE__)
typedef struct {
    void *thread, *env;
    void (*invoke)(void *, uintptr_t);
    uintptr_t request;
    int stopping, notified;
#ifdef _WIN32
    SRWLOCK lock;
    CONDITION_VARIABLE ready;
#else
    pthread_mutex_t lock;
    pthread_cond_t ready;
#endif
} tn_blocking_worker;

static void tn_worker_lock(tn_blocking_worker *w) {
#ifdef _WIN32
    AcquireSRWLockExclusive(&w->lock);
#else
    pthread_mutex_lock(&w->lock);
#endif
}
static void tn_worker_unlock(tn_blocking_worker *w) {
#ifdef _WIN32
    ReleaseSRWLockExclusive(&w->lock);
#else
    pthread_mutex_unlock(&w->lock);
#endif
}
static void tn_worker_signal(tn_blocking_worker *w) {
#ifdef _WIN32
    WakeConditionVariable(&w->ready);
#else
    pthread_cond_signal(&w->ready);
#endif
}
static void tn_worker_sleep(tn_blocking_worker *w) {
#ifdef _WIN32
    SleepConditionVariableSRW(&w->ready, &w->lock, INFINITE, 0);
#else
    pthread_cond_wait(&w->ready, &w->lock);
#endif
}

/* Latch a stream's readiness even if its handler hasn't parked yet.
   Release the mutex before rejoining the collector's safepoint protocol. */
void tn_blocking_worker_notify(void *handle) {
    tn_blocking_worker *w = handle;
    tn_worker_lock(w);
    w->notified = 1;
    tn_worker_signal(w);
    tn_worker_unlock(w);
}

static void tn_worker_park(tn_blocking_worker *w) {
    tn_worker_lock(w);
    while (!w->notified && !w->stopping) tn_worker_sleep(w);
    w->notified = 0;
    tn_worker_unlock(w);
}

void tn_blocking_worker_wait(void *handle) {
    TN_GC_BLOCKING(tn_worker_park(handle));
}

static uintptr_t tn_worker_take(tn_blocking_worker *w) {
    tn_worker_lock(w);
    while (!w->request && !w->stopping) tn_worker_sleep(w);
    uintptr_t request = w->request;
    w->request = 0;
    tn_worker_unlock(w);
    return request;
}

static void *tn_worker_loop(void *arg) {
    tn_blocking_worker *w = arg;
#ifndef TN_NO_GC
    /* Reuse the worker's own registry record. An idle worker owns no
       managed roots, so leave it out of the collector's stack scan. */
    tn_gc_thread registration;
    char marker = 0;
#endif
    for (;;) {
        uintptr_t request = tn_worker_take(w);
        if (!request) return NULL;
#ifndef TN_NO_GC
        tn_gc_register(&registration, &marker);
#endif
        w->invoke(w->env, request);
#ifndef TN_NO_GC
        tn_gc_unregister();
#endif
    }
}

static void tn_worker_free(tn_blocking_worker *w) {
#ifndef _WIN32
    pthread_cond_destroy(&w->ready);
    pthread_mutex_destroy(&w->lock);
#endif
    free(w);
}

int tn_blocking_worker_submit(void **slot, void (*invoke)(void *, uintptr_t),
                              void *env, uintptr_t request) {
    tn_blocking_worker *w = *slot;
    if (!w) {
        w = calloc(1, sizeof *w);
        if (!w) return 0;
#ifdef _WIN32
        InitializeSRWLock(&w->lock);
        InitializeConditionVariable(&w->ready);
#else
        if (pthread_mutex_init(&w->lock, NULL)) { free(w); return 0; }
        if (pthread_cond_init(&w->ready, NULL)) {
            pthread_mutex_destroy(&w->lock);
            free(w);
            return 0;
        }
#endif
        w->invoke = invoke;
        w->env = env;
        w->request = request;
        *slot = w;
        if (!tn_host_spawn(tn_worker_loop, w, &w->thread)) {
            *slot = NULL;
            tn_worker_free(w);
            return 0;
        }
        return 1;
    }
    tn_worker_lock(w);
    int available = !w->request && !w->stopping;
    if (available) {
        w->request = request;
        tn_worker_signal(w);
    }
    tn_worker_unlock(w);
    return available;
}

void tn_blocking_worker_join(void *handle) {
    tn_blocking_worker *w = handle;
    tn_worker_lock(w);
    w->stopping = 1;
    tn_worker_signal(w);
    tn_worker_unlock(w);
    TN_GC_BLOCKING(tn_host_join(w->thread));
    tn_worker_free(w);
}
#else
int tn_blocking_worker_submit(void **slot, void (*invoke)(void *, uintptr_t),
                              void *env, uintptr_t request) {
    (void)slot; (void)invoke; (void)env; (void)request;
    return 0;
}
void tn_blocking_worker_join(void *handle) { (void)handle; }
void tn_blocking_worker_notify(void *handle) { (void)handle; }
void tn_blocking_worker_wait(void *handle) { (void)handle; }
#endif

void tn_parallel_ensure_backend(void) {
    if (tn_parallel_installed) return;
    /* Phase 47 §1 stage gate (A47-01): concurrent dispatch is **opt-in** until
       the thread-safe runtime foundations and the analyses that must reject the
       unsound programs are closed (A18-01, A18-03, A45-03, A47-02,
       A50-owning-storage-02). Without `TN_PARALLEL_WORKERS` the backend is not
       installed, so the capacity stays one and every region runs the design §46
       single-slot schedule — a legal execution of every region that must be
       observably equivalent to the concurrent one. A value <= 1 asks for the
       sequential schedule explicitly. */
    const char* env = getenv("TN_PARALLEL_WORKERS");
    if (!env || !*env) return;
    long requested = strtol(env, 0, 10);
    if (requested <= 1) return;
    int64_t capacity = tn_host_capacity();
    if (capacity > (int64_t)requested) capacity = (int64_t)requested;
    if (capacity > TN_PARALLEL_MAX_SLOTS) capacity = TN_PARALLEL_MAX_SLOTS;
    if (capacity < 1) capacity = 1;
    tn_parallel_set_backend(tn_host_spawn, tn_host_join, capacity);
}

static _Thread_local int64_t tn_parallel_worker = -1;

/* The slot this thread is running a chunk under, or -1 outside a chunk. The pool's
   analogue of `tn_parallel_active_slot`, and what a test observes parallelism with. */
int64_t tn_parallel_current_worker(void) { return tn_parallel_worker; }

/* --- Failure frames of a `parallel for` (Phase 47 increment H1, design D3/D8) ----------
   A body that fails records its error here instead of returning it: the outlined body is a
   unit function run by the pool. `tn_pfail_begin` creates the frame on the calling thread and
   leaves it *pending*; the next `tn_parallel_for` on that thread claims it and runs every
   chunk with it active. A failure is exceptional, so the records live in one lock-protected
   growable table (index, error bytes) instead of a slot per iteration, and the aggregate is
   built at the join in index order. The frame and its tables are collector blocks, so a
   managed pointer inside an error value stays reachable. The lowest recorded index is the
   frame's `min`: after a failure at index `i`, an iteration above `i` that has not started is
   skipped (the prefix rule), while iterations below `i` still run. */
#define TN_PFAIL_BLOCK 8
typedef struct tn_pfail_block {
    struct tn_pfail_block* next;
    int64_t used;
    int64_t idx[TN_PFAIL_BLOCK];
    /* `TN_PFAIL_BLOCK` slots of `esize` bytes follow. */
} tn_pfail_block;

typedef struct tn_pfail_frame {
    int lock;
    int64_t min;
    int64_t esize;
    int64_t len;
    tn_pfail_block* head;
    tn_pfail_block* tail;
    /* Built by `tn_pfail_count`: the records in iteration order (pointers to the slots). */
    int64_t* order;
    unsigned char** slots;
} tn_pfail_frame;

static _Thread_local tn_pfail_frame* tn_pfail_pending = 0;
static _Thread_local tn_pfail_frame* tn_pfail_running = 0;
static _Thread_local int64_t tn_pfail_iter = 0;

typedef struct tn_parallel_chunk {
    tn_parallel_body body;
    void* env;
    int64_t start;
    int64_t end;
    int64_t slot;
    tn_pfail_frame* pfail;
    /* Set by the worker once it has left the GC, so the caller can wait for its helpers
       *through* a safepoint instead of blocking in a join while still registered — a
       registered thread that never reaches a safepoint stalls a collection (the hazard
       `crates/runtime-c/tests/threadsafe_gc.rs` records). */
    int done;
} tn_parallel_chunk;

/* The iteration loop of one chunk. With a failure frame active, the iteration index is
   published to the thread (`tn_pfail_slot` reads it) and an iteration above the lowest
   recorded failure is not started (the prefix rule); the previous values are restored, so a
   region nested inside the body keeps the outer iteration's index. */
static void tn_parallel_run_loop(tn_parallel_body body, void* env, int64_t start, int64_t end, tn_pfail_frame* pfail) {
    if (!pfail) {
        for (int64_t i = start; i < end; i++) body(env, i);
        return;
    }
    tn_pfail_frame* saved_frame = tn_pfail_running;
    int64_t saved_iter = tn_pfail_iter;
    tn_pfail_running = pfail;
    for (int64_t i = start; i < end; i++) {
        if (i > __atomic_load_n(&pfail->min, __ATOMIC_RELAXED)) break;
        tn_pfail_iter = i;
        body(env, i);
    }
    tn_pfail_running = saved_frame;
    tn_pfail_iter = saved_iter;
}

static void* tn_parallel_chunk_run(void* arg) {
    tn_parallel_chunk* chunk = (tn_parallel_chunk*)arg;
    char stack_marker = 0;
    tn_gc_thread_enter(&stack_marker);
    /* A helper thread starts outside any chunk, but a *nested* pool call runs its own
       chunks on a worker that already has a slot, so the slot is saved and restored
       rather than cleared: a region's work must see its own slot after an inner region
       returns (design §42's nesting). */
    int64_t saved = tn_parallel_worker;
    tn_parallel_worker = chunk->slot;
    /* §35.1 chunk start/end: the chunk boundaries are mandatory safepoints, not the loop. */
    tn_gc_safepoint();
    tn_parallel_run_loop(chunk->body, chunk->env, chunk->start, chunk->end, chunk->pfail);
    tn_gc_safepoint();
    tn_parallel_worker = saved;
    tn_gc_thread_exit();
    __atomic_store_n(&chunk->done, 1, __ATOMIC_RELEASE);
    return 0;
}

static void tn_parallel_run_range(tn_parallel_body body, void* env, int64_t start, int64_t end, int64_t slot, tn_pfail_frame* pfail) {
    int64_t saved = tn_parallel_worker;
    tn_parallel_worker = slot;
    /* §35.1 chunk start/end: the caller's own slice is a chunk too. */
    tn_gc_safepoint();
    tn_parallel_run_loop(body, env, start, end, pfail);
    tn_gc_safepoint();
    tn_parallel_worker = saved;
}

/* The actual participating slot count of the last pool call on this thread
   (CR-runtime-c-10). `tn_parallel_workers` is a *grant* bound computed before the
   call; a platform whose spawn fails part-way participates on fewer slots, and a
   nested call always uses one. This records what really ran. */
/* Adaptive serial fallback (design D.3, A47-05). A range whose iterations have no cost
   hint (`grainsize` unset) and that is shorter than this many iterations runs on the
   calling thread: starting and joining a helper costs more than a handful of iterations
   can repay, and one slot is a legal schedule for every region (design §46). An explicit
   `grainsize` is the author's statement about the work, so it is always honoured. */
#define TN_PARALLEL_AUTO_MIN_ITERS 64

/* The participating-slot bound for `count` iterations at `grainsize` (0 = unset). Both
   `tn_parallel_for` and `tn_parallel_workers` use it, so the bound a caller sizes its
   per-slot storage with is exactly what the dispatch uses. */
static int64_t tn_parallel_plan(int64_t count, int64_t grainsize) {
    /* The compiler reserves -1 for forced serial execution. Both the slot
       count and the call use this plan, including reducers and slot locals. */
    if (grainsize == -1) return 1;
    int unset = grainsize < 1;
    if (unset && count < TN_PARALLEL_AUTO_MIN_ITERS) return 1;
    if (grainsize < 1) grainsize = 1;
    int64_t chunks = (count + grainsize - 1) / grainsize;
    int64_t workers = tn_parallel_granted;
    if (workers > chunks) workers = chunks;
    if (workers < 1) workers = 1;
    return workers;
}

static _Thread_local int64_t tn_parallel_last = 0;

int64_t tn_parallel_last_participants(void) { return tn_parallel_last; }

void tn_parallel_for(int64_t count, int64_t grainsize, void* closure) {
    tn_parallel_ensure_backend();
    tn_pfail_frame* pfail = tn_pfail_pending;
    tn_pfail_pending = 0;
    if (count <= 0 || !closure) {
        tn_parallel_last = 0;
        return;
    }
    /* The body arrives as the compiler's closure pair by address: code first, then the
       environment (the layout both backends already use for every closure call). */
    void** pair = (void**)closure;
    tn_parallel_body body = (tn_parallel_body)pair[0];
    void* env = pair[1];
    if (!body) return;
    /* Phase 47 §6.12: a region nested inside a chunk inherits the executor. This
       runtime's executor is spawn-and-join, so the current worker runs the whole
       nested range on its own slot instead of starting a private pool; creating one
       per nesting level oversubscribes the machine (up to `capacity^depth` threads,
       A47-04). The outer region's implicit join still waits for this call to return,
       and one slot is a legal schedule for every region (design §46). */
    if (tn_parallel_worker >= 0) {
        tn_parallel_run_range(body, env, 0, count, tn_parallel_worker, pfail);
        tn_parallel_last = 1;
        return;
    }
    int64_t workers = tn_parallel_plan(count, grainsize);
    if (grainsize < 1) grainsize = 1;
    int64_t chunks = (count + grainsize - 1) / grainsize;
    int64_t per_worker = (chunks + workers - 1) / workers;
    tn_parallel_chunk* work = (tn_parallel_chunk*)malloc(sizeof(tn_parallel_chunk) * (size_t)workers);
    void** handles = workers > 1 ? (void**)malloc(sizeof(void*) * (size_t)(workers - 1)) : 0;
    /* CR-runtime-c-09: both buffers were used unchecked. */
    if (!work || (workers > 1 && !handles)) tn_alloc_abort("out of memory");
    int64_t started = 0;
    for (int64_t slot = 1; slot < workers && tn_parallel_spawn; slot++) {
        int64_t first = slot * per_worker;
        if (first >= chunks) break;
        int64_t last = first + per_worker;
        if (last > chunks) last = chunks;
        tn_parallel_chunk* chunk = &work[slot];
        chunk->body = body;
        chunk->env = env;
        chunk->start = first * grainsize;
        chunk->end = last * grainsize;
        if (chunk->end > count) chunk->end = count;
        chunk->slot = slot;
        chunk->pfail = pfail;
        __atomic_store_n(&chunk->done, 0, __ATOMIC_RELAXED);
        if (!tn_parallel_spawn(tn_parallel_chunk_run, chunk, &handles[started])) break;
        started++;
    }
    /* The calling thread is one of the granted slots, so it runs the first slice while
       the helpers run theirs; the joins below are the region's implicit join. */
    int64_t own_end = per_worker * grainsize;
    if (own_end > count) own_end = count;
    tn_parallel_run_range(body, env, 0, own_end, 0, pfail);
    /* Wait for the helpers through the collector's safepoint (the same rule the lock and
       barrier spins follow: a blocked mutator must not stall the rendezvous), then reap
       the threads. */
    for (int64_t i = 0; i < started; i++) {
        tn_parallel_chunk* chunk = &work[i + 1];
        while (!__atomic_load_n(&chunk->done, __ATOMIC_ACQUIRE)) tn_gc_safepoint();
    }
    for (int64_t i = 0; i < started; i++) tn_parallel_join(handles[i]);
    /* Whatever the platform could not start runs here. */
    int64_t covered = (started + 1) * per_worker;
    int64_t participants = started + 1;
    if (covered < chunks) {
        tn_parallel_run_range(body, env, covered * grainsize, count, started + 1, pfail);
        participants += 1;
    }
    free(handles);
    free(work);
    /* Set last, so a nested call made by the caller's own slice (which records 1 on
       this thread) does not overwrite the outer region's count. */
    tn_parallel_last = participants;
}

/* The *grant bound* for a pool call over `count` with `grainsize`: the maximum
   participating slot count, computed exactly as `tn_parallel_for` computes `workers`
   so a caller can size per-slot storage *before* the call (Phase 47 increment E's
   per-slot views). It is an upper bound, not a promise: a failed `tn_parallel_spawn`
   participates on fewer slots, and a nested call (A47-04) runs the whole range on the
   caller's slot, so it is always 1. A caller that needs the actual count after the
   call reads `tn_parallel_last_participants`; over-estimating is safe for the
   reduction cells because unused cells start at the combine identity (or the
   binding's value for an idempotent combine), so the fold is unchanged
   (CR-runtime-c-10). The backend is ensured first for the same reason as before:
   `tn_parallel_for` installs the hosted default lazily. */
static void* tn_alloc_checked_aligned(size_t size, size_t align);

/* The frame API (Phase 47 increment H1). `begin` is called by the thread that will run the
   `parallel for`; `slot` by the failing body; `count`/`index`/`ptr` by the join, which reads the
   records in index order; `end` drops the pending claim if no pool call took it. */
void* tn_pfail_begin(int64_t esize) {
    tn_pfail_frame* f = (tn_pfail_frame*)tn_alloc_checked_aligned(sizeof(tn_pfail_frame), 8);
    f->esize = esize < 1 ? 1 : esize;
    f->min = INT64_MAX;
    tn_pfail_pending = f;
    return f;
}

static void tn_pfail_lock(tn_pfail_frame* f) {
    while (__atomic_exchange_n(&f->lock, 1, __ATOMIC_ACQUIRE)) tn_gc_safepoint();
}

static void tn_pfail_unlock(tn_pfail_frame* f) {
    __atomic_store_n(&f->lock, 0, __ATOMIC_RELEASE);
}

/* Reserves the record of the failing iteration and returns its slot, which the caller then
   fills (the library moves the error value into it). Slots never move: a block is added when
   the last one is full, never reallocated, so a thread still writing its slot is unaffected by
   another thread's reservation. */
void* tn_pfail_slot_at(void* frame, int64_t index);
void* tn_pfail_slot(void* frame) {
    return tn_pfail_slot_at(frame, tn_pfail_iter);
}

/* The same reservation for an explicit index: the canonical node id of a `parallel` region's
   failing node (Phase 47 rev 66), which has no loop iteration to read it from. */
void* tn_pfail_slot_at(void* frame, int64_t index) {
    tn_pfail_frame* f = (tn_pfail_frame*)frame;
    if (!f) return 0;
    tn_pfail_lock(f);
    if (!f->tail || f->tail->used == TN_PFAIL_BLOCK) {
        tn_pfail_block* b = (tn_pfail_block*)tn_alloc_checked_aligned(sizeof(tn_pfail_block) + (size_t)TN_PFAIL_BLOCK * (size_t)f->esize, 8);
        if (f->tail) f->tail->next = b; else f->head = b;
        f->tail = b;
    }
    tn_pfail_block* b = f->tail;
    unsigned char* slot = (unsigned char*)(b + 1) + (size_t)b->used * (size_t)f->esize;
    b->idx[b->used] = index;
    b->used++;
    f->len++;
    if (index < f->min) __atomic_store_n(&f->min, index, __ATOMIC_RELAXED);
    tn_pfail_unlock(f);
    return slot;
}

/* Orders the records by iteration index (insertion sort over the slot pointers: failures are
   few, and the slots themselves never move) and returns how many there are. Called once, at
   the join, after every helper has been joined. */
int64_t tn_pfail_count(void* frame) {
    tn_pfail_frame* f = (tn_pfail_frame*)frame;
    if (!f) return 0;
    if (f->order) return f->len;
    int64_t n = f->len;
    f->order = (int64_t*)tn_alloc_checked_aligned((size_t)(n ? n : 1) * sizeof(int64_t), 8);
    f->slots = (unsigned char**)tn_alloc_checked_aligned((size_t)(n ? n : 1) * sizeof(void*), 8);
    int64_t k = 0;
    for (tn_pfail_block* b = f->head; b; b = b->next) {
        for (int64_t i = 0; i < b->used; i++, k++) {
            int64_t key = b->idx[i];
            unsigned char* slot = (unsigned char*)(b + 1) + (size_t)i * (size_t)f->esize;
            int64_t j = k - 1;
            while (j >= 0 && f->order[j] > key) {
                f->order[j + 1] = f->order[j];
                f->slots[j + 1] = f->slots[j];
                j--;
            }
            f->order[j + 1] = key;
            f->slots[j + 1] = slot;
        }
    }
    return n;
}

int64_t tn_pfail_index(void* frame, int64_t k) {
    tn_pfail_frame* f = (tn_pfail_frame*)frame;
    return (f && f->order && k >= 0 && k < f->len) ? f->order[k] : -1;
}

void* tn_pfail_ptr(void* frame, int64_t k) {
    tn_pfail_frame* f = (tn_pfail_frame*)frame;
    return (f && f->order && k >= 0 && k < f->len) ? (void*)f->slots[k] : 0;
}

/* Phase 47 rev 67 (increment H3a): whether the iteration running on this thread has been
   cancelled. A pooled `parallel for` with a failure frame cancels every iteration above the
   lowest recorded failure (the prefix rule of D8): once index `i` failed, a higher iteration that
   already started stops at its next `cancellation.check()`. Without a frame, or outside a pooled
   body, nothing requests cancellation. */
int64_t tn_cancel_poll(void) {
    tn_pfail_frame* f = tn_pfail_running;
    return f && tn_pfail_iter > __atomic_load_n(&f->min, __ATOMIC_RELAXED);
}

/* Phase 47 rev 69: the serial schedule of a failing `parallel for` calls this before iteration `i`.
   It publishes the index (`tn_pfail_slot` reads it) and applies the prefix rule against the frame
   `begin` left pending: nonzero means a lower iteration already failed, so the loop stops. */
int64_t tn_pfail_serial_step(int64_t i) {
    tn_pfail_frame* f = tn_pfail_pending;
    if (!f) return 0;
    tn_pfail_iter = i;
    return i > __atomic_load_n(&f->min, __ATOMIC_RELAXED);
}

void tn_pfail_end(void* frame) {
    if (tn_pfail_pending == (tn_pfail_frame*)frame) tn_pfail_pending = 0;
}

int64_t tn_parallel_workers(int64_t count, int64_t grainsize) {
    tn_parallel_ensure_backend();
    if (tn_parallel_worker >= 0) return 1;
    if (count <= 0) return 1;
    return tn_parallel_plan(count, grainsize);
}

/* Region-aware allocation: every allocation made while a region is active is
   arena-owned and freed when the region exits. Alignment is honored. A
   descriptor selects precise GC tracing; `0` keeps the conservative scan.
   The arena bump is an allocation from the collector's point of view, so it is
   a safepoint too (Phase 47 §4/§35.1, Phase 18 §5.7): a mutator whose only
   allocations are region ones must still park, or it stalls the rendezvous. */
static void* tn_alloc_checked_desc(size_t size, size_t align, void* desc) {
#ifdef TN_NO_GC
    /* Phase 18 §13 item 3: no header and no list; the block is the base of a
       system allocation, zero-filled, and `tn_dealloc` releases it. */
    (void)desc;
    if (size == 0) size = 1;
    if (align < 1) align = 1;
    if (!tn_align_is_pow2(align)) tn_alloc_ice("alignment is not a power of two");
    void* p = tn_system_alloc((uint64_t)size, (uint64_t)align);
    if (!p) tn_alloc_abort("out of memory");
    memset(p, 0, size);
    return p;
#else
    // CR-runtime-c-07: the region switch lives in tn_gc_alloc_desc, so this
    // wrapper and the raw entry point agree on ownership inside a region.
    return tn_gc_alloc_desc(size, align, desc);
#endif
}

static void* tn_alloc_checked_aligned(size_t size, size_t align) {
    return tn_alloc_checked_desc(size, align, 0);
}

/* A raw byte buffer with no managed-pointer fields (string data). */
static void tn_trace_none(void* p, size_t size, void (*marker)(void*)) { (void)p; (void)size; (void)marker; }

/* Runs the deterministic destructor recorded in the descriptor of the object
   `p` belongs to (Phase 17 §6.6, A17-01). An object outside the managed heap,
   or a descriptor with no destructor, is a no-op. The collector itself never
   runs destructors. */
void tn_drop_desc(void* p) {
#ifdef TN_NO_GC
    /* A `TN_NO_GC` block has no header, so there is no recorded destructor to
       run; the drop glue that owns the value runs it directly. */
    (void)p;
#else
    tn_gcobj* o = tn_gc_header(p);
    if (!o || !o->desc) return;
    tn_typedesc* d = (tn_typedesc*)o->desc;
    if (d->drop) d->drop(o->payload, o->size);
#endif
}
static tn_typedesc tn_desc_bytes = { 0, 1, tn_trace_none, 0 };

/* Backwards-compatible align-8 wrapper. */
static void* tn_alloc_checked(size_t size) { return tn_alloc_checked_aligned(size, 8); }

/* The failure path of an out-of-range index (the LLVM backend inlines the test). */
void tn_bounds_fail(void) {
    fputs("typednative: index out of bounds\n", stderr);
    abort();
}

/* Bounds check for slice indexing: aborts on an out-of-range index. */
void tn_bounds_check(int64_t index, int64_t len) {
    if (index < 0 || index >= len) {
        tn_bounds_fail();
    }
}

/* Bounds check for a range of `count` elements starting at `index`. */
void tn_bounds_check_range(int64_t index, int64_t count, int64_t len) {
    if (index < 0 || count < 0 || index + count > len) {
        fputs("typednative: index out of bounds\n", stderr);
        abort();
    }
}

/* Integer-arithmetic trap (Phase 03 rev 17, D3/RC-10): a runtime `+`/`-`/`*`
   overflow, division by zero, `MIN / -1`, or a shift count >= the operand width
   aborts with a message, matching the constant evaluator's E0314. Both backends
   pass the same integer `kind` so the message is identical:
   0 = overflow, 1 = division by zero, 2 = shift count. */
void tn_arith_trap(int32_t kind) {
    const char* msg = (kind == 1) ? "division by zero"
                    : (kind == 2) ? "shift count"
                    : (kind == 3) ? "invalid value at the Public ABI boundary"
                                  : "arithmetic overflow";
    fputs("typednative: ", stderr);
    fputs(msg, stderr);
    fputs("\n", stderr);
    abort();
}

/* --- User-facing locks (Phase 47 increment F, design §19) -----------------
   A `Mutex`'s lock word is *caller* storage: the runtime owns the algorithm, not
   the object, so a library binds these three functions over the word it embeds
   (a 4-byte atomic word, the same representation `Atomic<i32>` has). Blocking
   here must not stall a collection, so the spin reaches the collector's
   safepoint: a mutator parked in this loop is a mutator the stop-the-world
   rendezvous can admit (phase-47 §1), and the collector never takes a user
   lock, so a holder waiting for a collection and a spinner waiting for the lock
   always make progress. */
void tn_mutex_lock(void* word) {
    int* w = (int*)word;
    while (__atomic_exchange_n(w, 1, __ATOMIC_ACQUIRE) != 0)
        tn_gc_safepoint();
}

void tn_mutex_unlock(void* word) {
    __atomic_store_n((int*)word, 0, __ATOMIC_RELEASE);
}

/* Non-blocking acquisition: 1 when the lock was taken, 0 when it was held. */
int64_t tn_mutex_try_lock(void* word) {
    return __atomic_exchange_n((int*)word, 1, __ATOMIC_ACQUIRE) == 0;
}

/* For deadline-aware retry loops. Do not reach a safepoint holding the mutex. */
int64_t tn_mutex_try_lock_step(void* word) {
    if (tn_mutex_try_lock(word)) return 1;
    tn_gc_safepoint();
    return 0;
}

/* --- Reader/writer locks (Phase 47 increment F, design §19) ----------------
   The `RwLock` policy's lock word is the same caller-storage `int` a `Mutex`
   uses, so `Shared<T, Policy>` keeps one layout for every policy: bit 0 is the
   writer flag and the remaining bits count the active readers (*2, since the
   low bit is taken). A reader waits for the writer flag to clear and then
   claims a read slot; a writer waits for the whole word to be zero, which
   excludes other writers and every reader. The spin reaches the collector
   safepoint for the same reason the mutex's does: a blocked mutator must stay
   admissible to the stop-the-world rendezvous.
   v1 has no writer preference, so a steady stream of readers can defer a writer
   (recorded limitation, phase-47 section 13). */
void tn_rwlock_read_lock(void* word) {
    int* w = (int*)word;
    for (;;) {
        int cur = __atomic_load_n(w, __ATOMIC_RELAXED);
        if (!(cur & 1)
            && __atomic_compare_exchange_n(w, &cur, cur + 2, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED))
            return;
        tn_gc_safepoint();
    }
}

void tn_rwlock_read_unlock(void* word) { __atomic_sub_fetch((int*)word, 2, __ATOMIC_RELEASE); }

void tn_rwlock_write_lock(void* word) {
    int* w = (int*)word;
    int expected = 0;
    while (!__atomic_compare_exchange_n(w, &expected, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) {
        expected = 0;
        tn_gc_safepoint();
    }
}

void tn_rwlock_write_unlock(void* word) { __atomic_store_n((int*)word, 0, __ATOMIC_RELEASE); }

/* --- Dynamic rendezvous (Phase 47 increment G, design §56) ------------------
   Design §56 keeps dynamic repeated rendezvous in the library ("dynamic repeated
   rendezvous should use library Barrier"), so the runtime owns the algorithm over
   *caller* storage the way it does for the locks: `word` points at the barrier's
   two-word block (`int64_t[2]`, an arrival count and its generation). Sense reversal (the
   generation) is what lets one barrier serve repeated rounds without a thread that
   is slow to leave one round blocking the next. The spin reaches the collector
   safepoint for the same reason the lock spins do: a blocked mutator must stay
   admissible to the stop-the-world rendezvous, and design §35.1 lists a blocking
   Barrier operation as a mandatory safepoint.
   The library wrapper (`std.sync`'s `Barrier(count)` and its `wait`) and the
   placement of these waits in a region's schedule arrive with the worker pool of
   increment I: this build's single-slot schedule cannot have two participants reach
   one barrier, so the primitive is landed and stress-tested here rather than
   exposed as a usable surface yet. */
void tn_barrier_wait(void* word, uint64_t count) {
    /* CR-runtime-c-12: the caller's block is `int64_t word[2]` (16 bytes, 8-aligned):
       word[0] is the arrival count of the current round, word[1] is its generation,
       both zero-initialised. This is the layout of `std.sync.Barrier.state` (`[i64; 2]`);
       the runtime reads exactly these two 64-bit words and nothing else. `count` is the
       number of participants of every round (at least 1). */
    int64_t* arrived = (int64_t*)word;
    int64_t* generation = arrived + 1;
    int64_t gen = __atomic_load_n(generation, __ATOMIC_ACQUIRE);
    if ((uint64_t)__atomic_add_fetch(arrived, 1, __ATOMIC_ACQ_REL) == count) {
        __atomic_store_n(arrived, 0, __ATOMIC_RELAXED);
        __atomic_add_fetch(generation, 1, __ATOMIC_RELEASE);
        return;
    }
    while (__atomic_load_n(generation, __ATOMIC_ACQUIRE) == gen)
        tn_gc_safepoint();
}

/* --- Standard-library allocator entry points (Phase 50 §5.1, P50-07-R2) ------
   The target default capability that `alloc.allocator`'s `DefaultAllocator`
   binds, plus the abort entry point of the infallible paths (P50-08-R4,
   §6.1: `panic` aborts without unwinding). These are public symbols with a
   `uint64_t` interface so a library `extern(native)` declaration matches
   exactly; they are thin wrappers over the collector's allocator and own no
   state of their own (`dealloc` is the collector's release hook, which
   currently reclaims nothing). */
void* tn_default_alloc(uint64_t size, uint64_t align) {
    return tn_alloc_checked_aligned((size_t)(size > 0 ? size : 1), (size_t)(align > 0 ? align : 1));
}
/* A block the collector does not scan: the caller (`Array<T>` with `T.PointerFree`) promises it
   never holds a pointer into managed memory (Phase 18 / Phase 50 allocator). */
void* tn_default_alloc_atomic(uint64_t size, uint64_t align) {
    return tn_alloc_checked_desc((size_t)(size > 0 ? size : 1), (size_t)(align > 0 ? align : 1), &tn_desc_bytes);
}
void tn_default_dealloc(void* p) {
#ifdef TN_NO_GC
    tn_system_free(p, 0);
#else
    (void)p;
#endif
}
void tn_default_memcpy(void* dst, void* src, uint64_t size) {
    memmove(dst, src, (size_t)size);
}
void tn_default_memset(void* dst, uint8_t value, uint64_t size) {
    memset(dst, (int)value, (size_t)size);
}
void tn_default_abort(void) {
    fputs("typednative: aborted (allocation failure)\n", stderr);
    abort();
}

/* --- Assertion failure (Phase 03 section 5.13, Phase 20 section 13) --------------
   The failure line goes to stderr and the process terminates through the Phase 53 abort, so
   `expect_abort("assertion failed")` can match it. The optional message is printed by the
   library to stdout before the call (a string cannot cross the native boundary), so the
   stdout buffer is flushed first to keep the two streams in order. */
void tn_assert_fail(void) {
    fflush(stdout);
    fputs("typednative: assertion failed\n", stderr);
    abort();
}
void tn_assert_eq_fail(void) {
    fflush(stdout);
    fputs("typednative: assertion failed: left != right (no textual form)\n", stderr);
    abort();
}
void tn_assert_no_leak_unavailable(void) {
    fflush(stdout);
    fputs("typednative: assert_no_leak needs the no-GC mode (--no-gc): the collecting runtime releases nothing on dealloc\n", stderr);
    abort();
}
uint64_t tn_no_gc_mode(void) {
#ifdef TN_NO_GC
    return 1;
#else
    return 0;
#endif
}

/* --- Native test harness (Phase 44 section 25) ---------------------------------
   The generated `main` of a test binary asks which test to run (`TN_TEST_INDEX`, set by the
   runner for one process per test) and announces itself on stderr before calling it, so the
   runner can tell a global initializer that died from a test that aborted. */
int64_t tn_test_index(void) {
    const char* value = getenv("TN_TEST_INDEX");
    return value ? (int64_t)strtoll(value, 0, 10) : -1;
}
/* Phase08 P08.5.8e: coverage is opt-in at LLVM emission; logging itself uses
   hosted libc only and flushes before returning, including before an abort. */
#ifdef TN_ENABLE_COVERAGE
static atomic_flag tn_coverage_lock = ATOMIC_FLAG_INIT;
static FILE* tn_coverage_stream = NULL;
static int tn_coverage_failed = 0;
void tn_coverage_hit(const char* build_id, uint64_t point_id) {
    const char* path = getenv("TN_COVERAGE_FILE");
    if (!path || !*path) return;
    tn_gc_lock(&tn_coverage_lock);
    if (!tn_coverage_failed) {
        if (!tn_coverage_stream) tn_coverage_stream = fopen(path, "ab");
        if (!tn_coverage_stream ||
            fprintf(tn_coverage_stream, "%s %llu\n", build_id, (unsigned long long)point_id) < 0 ||
            fflush(tn_coverage_stream) != 0) {
            tn_coverage_failed = 1;
            fputs("tn-coverage: write failed\n", stderr);
            fflush(stderr);
        }
    }
    tn_gc_unlock(&tn_coverage_lock);
}
#endif
void tn_test_start(void) {
    fflush(stdout);
    fputs("tn-test: start\n", stderr);
    fflush(stderr);
}

/* --- Optimization barrier (Phase 50 section 4.1.1) ---------------------------
   `core.mem.black_box` stores its argument in a slot and hands the slot's address to this
   function: an opaque, never-inlined call whose empty asm claims to read and write memory,
   so the optimizer can neither assume the value is unused nor know what it holds. It is
   the same device as Rust's `black_box`. */
#if defined(__clang__) || defined(__GNUC__)
__attribute__((noinline))
#endif
void tn_black_box(void* p) {
#if defined(__clang__) || defined(__GNUC__)
    __asm__ volatile("" : : "r"(p) : "memory");
#else
    (void)p;
#endif
}

/* --- Monotonic clock (Phase 51 section 2.9) ---------------------------------
   `tn_clock_monotonic_ns` is the provider behind `std.time.Instant.now()`: nanoseconds
   from an unspecified epoch that never goes backwards. Windows reads the performance
   counter (the frequency is queried once and cached; the conversion splits seconds from
   the remainder so it cannot overflow for any realistic uptime); POSIX reads
   `CLOCK_MONOTONIC`. A provider failure aborts with a `typednative: clock ...` line (Phase
   53 section 2.9): it never returns a fabricated value that would make a measurement
   silently meaningless. A target with neither API aborts at the first call. */
/* --- Wall clock (Phase 58 section 2.7) -------------------------------------
   `tn_clock_realtime_ns` is the provider behind `std.date.now()`: nanoseconds since
   1970-01-01T00:00:00Z (POSIX time, no leap seconds). Windows reads
   `GetSystemTimePreciseAsFileTime` (100 ns ticks since 1601); POSIX reads
   `CLOCK_REALTIME`. A failure aborts like the monotonic clock. */
#if defined(_WIN32)
int64_t tn_clock_realtime_ns(void) {
    FILETIME ft;
    GetSystemTimePreciseAsFileTime(&ft);
    int64_t ticks = (int64_t)(((uint64_t)ft.dwHighDateTime << 32) | (uint64_t)ft.dwLowDateTime);
    return (ticks - 116444736000000000LL) * 100LL;
}
#elif defined(__unix__) || defined(__APPLE__)
#include <time.h>
int64_t tn_clock_realtime_ns(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_REALTIME, &ts) != 0) {
        fputs("typednative: clock failure (clock_gettime realtime)\n", stderr);
        abort();
    }
    return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
}
#else
int64_t tn_clock_realtime_ns(void) {
    fputs("typednative: clock failure (no real-time clock on this target)\n", stderr);
    abort();
}
#endif

#if defined(_WIN32)
int64_t tn_clock_monotonic_ns(void) {
    static int64_t frequency = 0;
    LARGE_INTEGER now;
    if (frequency == 0) {
        LARGE_INTEGER f;
        if (!QueryPerformanceFrequency(&f) || f.QuadPart <= 0) {
            fputs("typednative: clock failure (performance frequency)\n", stderr);
            abort();
        }
        frequency = (int64_t)f.QuadPart;
    }
    if (!QueryPerformanceCounter(&now)) {
        fputs("typednative: clock failure (performance counter)\n", stderr);
        abort();
    }
    int64_t ticks = (int64_t)now.QuadPart;
    int64_t seconds = ticks / frequency;
    int64_t rest = ticks % frequency;
    return seconds * 1000000000LL + (rest * 1000000000LL) / frequency;
}
#elif defined(__unix__) || defined(__APPLE__)
#include <time.h>
int64_t tn_clock_monotonic_ns(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) {
        fputs("typednative: clock failure (clock_gettime)\n", stderr);
        abort();
    }
    return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
}
#else
int64_t tn_clock_monotonic_ns(void) {
    fputs("typednative: clock failure (no monotonic clock on this target)\n", stderr);
    abort();
}
#endif

/* --- Process bootstrap and environment (Phase 51 section 2.10) ---------------
   `std.env.EnvironmentView` reads the program arguments, the environment variables and the
   working directory through these functions. The arguments and the variables are captured
   once, as UTF-8, when the generated entry calls `tn_process_init(argc, argv)` (a program
   that never calls it, such as one built by the frozen C backend, captures lazily on first
   use). Text the operating system holds in another form is converted and anything that is
   not valid becomes U+FFFD (lossy in this revision). The captured strings live in `malloc`
   memory the program never frees, so the library can hand out a pointer and a length and
   copy from it; none of it is collector-managed, which keeps it valid under `TN_NO_GC`.
   Windows reads the wide command line and the wide environment block; POSIX reads `argv`
   and `environ`. */
typedef struct tn_os_text {
    char* ptr;
    size_t len;
} tn_os_text;

static tn_os_text* tn_proc_args = 0;
static size_t tn_proc_argc = 0;
static tn_os_text* tn_proc_env_names = 0;
static tn_os_text* tn_proc_env_values = 0;
static size_t tn_proc_envc = 0;
/* The exact form (Phase 51 section 2.18): raw bytes on POSIX, WTF-8 on Windows, one entry per
   entry above. */
static tn_os_text* tn_proc_args_raw = 0;
static tn_os_text* tn_proc_env_names_raw = 0;
static tn_os_text* tn_proc_env_values_raw = 0;
static size_t tn_proc_args_cap = 0, tn_proc_args_raw_count = 0, tn_proc_args_raw_cap = 0;
static size_t tn_proc_names_cap = 0, tn_proc_names_raw_count = 0, tn_proc_names_raw_cap = 0;
static size_t tn_proc_values_count = 0, tn_proc_values_cap = 0, tn_proc_values_raw_count = 0, tn_proc_values_raw_cap = 0;
static int tn_proc_ready = 0;

static void* tn_os_xmalloc(size_t n) {
    void* p = malloc(n > 0 ? n : 1);
    if (!p) tn_alloc_abort("out of memory (process bootstrap)");
    return p;
}

/* Copies `n` bytes, replacing every byte that is not part of a valid UTF-8 sequence with
   U+FFFD (EF BF BD). Overlong forms, surrogates and values above U+10FFFF are invalid. */
static tn_os_text tn_os_utf8_lossy(const unsigned char* s, size_t n) {
    char* out = (char*)tn_os_xmalloc(n * 3 + 1);
    size_t o = 0;
    size_t i = 0;
    while (i < n) {
        unsigned char b = s[i];
        size_t take = 0;
        if (b < 0x80) {
            take = 1;
        } else if (b >= 0xC2 && b <= 0xDF) {
            if (i + 1 < n && (s[i + 1] & 0xC0) == 0x80) take = 2;
        } else if (b >= 0xE0 && b <= 0xEF) {
            if (i + 2 < n && (s[i + 1] & 0xC0) == 0x80 && (s[i + 2] & 0xC0) == 0x80) {
                unsigned char b1 = s[i + 1];
                if (!((b == 0xE0 && b1 < 0xA0) || (b == 0xED && b1 > 0x9F))) take = 3;
            }
        } else if (b >= 0xF0 && b <= 0xF4) {
            if (i + 3 < n && (s[i + 1] & 0xC0) == 0x80 && (s[i + 2] & 0xC0) == 0x80
                && (s[i + 3] & 0xC0) == 0x80) {
                unsigned char b1 = s[i + 1];
                if (!((b == 0xF0 && b1 < 0x90) || (b == 0xF4 && b1 > 0x8F))) take = 4;
            }
        }
        if (take == 0) {
            out[o++] = (char)0xEF;
            out[o++] = (char)0xBF;
            out[o++] = (char)0xBD;
            i += 1;
        } else {
            memcpy(out + o, s + i, take);
            o += take;
            i += take;
        }
    }
    out[o] = 0;
    tn_os_text t;
    t.ptr = out;
    t.len = o;
    return t;
}

static void tn_proc_push(tn_os_text** list, size_t* count, size_t* cap, tn_os_text item) {
    if (*count == *cap) {
        size_t next = *cap ? *cap * 2 : 16;
        tn_os_text* grown = (tn_os_text*)tn_os_xmalloc(next * sizeof(tn_os_text));
        if (*count) memcpy(grown, *list, *count * sizeof(tn_os_text));
        free(*list);
        *list = grown;
        *cap = next;
    }
    (*list)[(*count)++] = item;
}

/* An argument: its lossy text and its exact form. */
static void tn_proc_push_arg(tn_os_text lossy, tn_os_text raw) {
    tn_proc_push(&tn_proc_args, &tn_proc_argc, &tn_proc_args_cap, lossy);
    tn_proc_push(&tn_proc_args_raw, &tn_proc_args_raw_count, &tn_proc_args_raw_cap, raw);
}

/* A variable: name and value, each lossy and exact. */
static void tn_proc_push_env(tn_os_text name, tn_os_text name_raw, tn_os_text value, tn_os_text value_raw) {
    tn_proc_push(&tn_proc_env_names, &tn_proc_envc, &tn_proc_names_cap, name);
    tn_proc_push(&tn_proc_env_names_raw, &tn_proc_names_raw_count, &tn_proc_names_raw_cap, name_raw);
    tn_proc_push(&tn_proc_env_values, &tn_proc_values_count, &tn_proc_values_cap, value);
    tn_proc_push(&tn_proc_env_values_raw, &tn_proc_values_raw_count, &tn_proc_values_raw_cap, value_raw);
}

#if defined(_WIN32)
#include <wchar.h>
static tn_os_text tn_os_utf8_from_wide(const wchar_t* w, size_t wn) {
    tn_os_text t;
    int need;
    if (wn == 0) {
        t.ptr = (char*)tn_os_xmalloc(1);
        t.ptr[0] = 0;
        t.len = 0;
        return t;
    }
    need = WideCharToMultiByte(CP_UTF8, 0, w, (int)wn, 0, 0, 0, 0);
    if (need <= 0) {
        t.ptr = (char*)tn_os_xmalloc(1);
        t.ptr[0] = 0;
        t.len = 0;
        return t;
    }
    t.ptr = (char*)tn_os_xmalloc((size_t)need + 1);
    WideCharToMultiByte(CP_UTF8, 0, w, (int)wn, t.ptr, need, 0, 0);
    t.ptr[need] = 0;
    t.len = (size_t)need;
    return t;
}

/* UTF-16 to WTF-8: a surrogate pair is one four-byte sequence and an unpaired surrogate is a
   three-byte sequence, so nothing is replaced and every Windows string round-trips. */
static tn_os_text tn_os_wtf8_text(const wchar_t* w, size_t n) {
    tn_os_text t;
    unsigned char* out = (unsigned char*)tn_os_xmalloc(n * 3 + 1);
    size_t i = 0, o = 0;
    while (i < n) {
        unsigned long c = (unsigned long)w[i];
        if (c >= 0xD800 && c <= 0xDBFF && i + 1 < n && w[i + 1] >= 0xDC00 && w[i + 1] <= 0xDFFF) {
            c = 0x10000 + ((c - 0xD800) << 10) + ((unsigned long)w[i + 1] - 0xDC00);
            i += 2;
        } else {
            i += 1;
        }
        if (c < 0x80) {
            out[o++] = (unsigned char)c;
        } else if (c < 0x800) {
            out[o++] = (unsigned char)(0xC0 | (c >> 6));
            out[o++] = (unsigned char)(0x80 | (c & 0x3F));
        } else if (c < 0x10000) {
            out[o++] = (unsigned char)(0xE0 | (c >> 12));
            out[o++] = (unsigned char)(0x80 | ((c >> 6) & 0x3F));
            out[o++] = (unsigned char)(0x80 | (c & 0x3F));
        } else {
            out[o++] = (unsigned char)(0xF0 | (c >> 18));
            out[o++] = (unsigned char)(0x80 | ((c >> 12) & 0x3F));
            out[o++] = (unsigned char)(0x80 | ((c >> 6) & 0x3F));
            out[o++] = (unsigned char)(0x80 | (c & 0x3F));
        }
    }
    out[o] = 0;
    t.ptr = (char*)out;
    t.len = o;
    return t;
}

/* The command line split with the rules of `CommandLineToArgvW`: the program name ends at
   the next quote or blank and has no escapes; elsewhere `2n` backslashes before a quote are
   `n` backslashes and toggle quoting, `2n+1` are `n` backslashes and a literal quote, and
   backslashes not before a quote are literal. */
static void tn_proc_capture_args(void) {
    const wchar_t* p = GetCommandLineW();
    wchar_t* buf;
    size_t len = p ? wcslen(p) : 0;
    buf = (wchar_t*)tn_os_xmalloc((len + 1) * sizeof(wchar_t));
    if (!p) return;
    /* the program name */
    {
        size_t b = 0;
        if (*p == L'"') {
            p++;
            while (*p && *p != L'"') buf[b++] = *p++;
            if (*p == L'"') p++;
        } else {
            while (*p && *p != L' ' && *p != L'\t') buf[b++] = *p++;
        }
        tn_proc_push_arg(tn_os_utf8_from_wide(buf, b), tn_os_wtf8_text(buf, b));
    }
    for (;;) {
        size_t b = 0;
        int in_quote = 0;
        int started = 0;
        while (*p == L' ' || *p == L'\t') p++;
        if (!*p) break;
        while (*p) {
            size_t slashes = 0;
            if (!in_quote && (*p == L' ' || *p == L'\t')) break;
            while (*p == L'\\') { slashes++; p++; }
            if (*p == L'"') {
                size_t k;
                for (k = 0; k < slashes / 2; k++) buf[b++] = L'\\';
                if (slashes % 2) {
                    buf[b++] = L'"';
                } else {
                    in_quote = !in_quote;
                }
                p++;
                started = 1;
            } else {
                size_t k;
                for (k = 0; k < slashes; k++) buf[b++] = L'\\';
                if (!*p) { if (slashes) started = 1; break; }
                if (!in_quote && (*p == L' ' || *p == L'\t')) { if (slashes) started = 1; break; }
                buf[b++] = *p++;
                started = 1;
            }
        }
        if (started || b > 0) {
            tn_proc_push_arg(tn_os_utf8_from_wide(buf, b), tn_os_wtf8_text(buf, b));
        }
    }
    free(buf);
}

static void tn_proc_capture_env(void) {
    wchar_t* block = GetEnvironmentStringsW();
    const wchar_t* e;
    if (!block) return;
    for (e = block; *e; e += wcslen(e) + 1) {
        size_t n = wcslen(e);
        size_t split = n;
        size_t k;
        /* a name may start with `=` (the per-drive working directories) */
        for (k = (e[0] == L'=') ? 1 : 0; k < n; k++) {
            if (e[k] == L'=') { split = k; break; }
        }
        {
            const wchar_t* vp = e + (split < n ? split + 1 : n);
            size_t vn = split < n ? n - split - 1 : 0;
            tn_proc_push_env(tn_os_utf8_from_wide(e, split), tn_os_wtf8_text(e, split),
                             tn_os_utf8_from_wide(vp, vn), tn_os_wtf8_text(vp, vn));
        }
    }
    FreeEnvironmentStringsW(block);
}
#else
#if defined(__APPLE__)
#include <crt_externs.h>
#define TN_ENVIRON (*_NSGetEnviron())
#else
extern char** environ;
#define TN_ENVIRON environ
#endif

/* The bytes as the OS gave them, copied. */
static tn_os_text tn_os_raw_copy(const unsigned char* bytes, size_t n) {
    tn_os_text t;
    t.ptr = (char*)tn_os_xmalloc(n + 1);
    if (n) memcpy(t.ptr, bytes, n);
    t.ptr[n] = 0;
    t.len = n;
    return t;
}

static void tn_proc_capture_posix(int argc, char** argv) {
    int i;
    char** e;
    for (i = 0; i < argc && argv; i++) {
        size_t n = strlen(argv[i]);
        tn_proc_push_arg(tn_os_utf8_lossy((const unsigned char*)argv[i], n),
                         tn_os_raw_copy((const unsigned char*)argv[i], n));
    }
    for (e = TN_ENVIRON; e && *e; e++) {
        const unsigned char* entry = (const unsigned char*)*e;
        size_t n = strlen(*e);
        size_t split = n;
        size_t k;
        const unsigned char* vp;
        size_t vn;
        for (k = 0; k < n; k++) {
            if (entry[k] == '=') { split = k; break; }
        }
        vp = entry + (split < n ? split + 1 : n);
        vn = split < n ? n - split - 1 : 0;
        tn_proc_push_env(tn_os_utf8_lossy(entry, split), tn_os_raw_copy(entry, split),
                         tn_os_utf8_lossy(vp, vn), tn_os_raw_copy(vp, vn));
    }
}

#endif

/* Captures the arguments and the environment. The first call wins; later calls (and the
   lazy call from an accessor) do nothing. `argv` is ignored on Windows, which reads the
   wide command line instead. */
void tn_process_init(int argc, char** argv) {
    if (tn_proc_ready) return;
    tn_proc_ready = 1;
#if defined(_WIN32)
    (void)argc;
    (void)argv;
    tn_proc_capture_args();
    tn_proc_capture_env();
#else
    tn_proc_capture_posix(argc, argv);
#endif
}

static void tn_proc_ensure(void) {
    if (!tn_proc_ready) tn_process_init(0, 0);
}

uint64_t tn_process_arg_count(void) {
    tn_proc_ensure();
    return (uint64_t)tn_proc_argc;
}
uint64_t tn_process_arg_ptr(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_argc ? (uint64_t)(uintptr_t)tn_proc_args[i].ptr : 0;
}
uint64_t tn_process_arg_len(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_argc ? (uint64_t)tn_proc_args[i].len : 0;
}
uint64_t tn_env_count(void) {
    tn_proc_ensure();
    return (uint64_t)tn_proc_envc;
}
uint64_t tn_env_name_ptr(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_envc ? (uint64_t)(uintptr_t)tn_proc_env_names[i].ptr : 0;
}
uint64_t tn_env_name_len(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_envc ? (uint64_t)tn_proc_env_names[i].len : 0;
}
uint64_t tn_env_value_ptr(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_envc ? (uint64_t)(uintptr_t)tn_proc_env_values[i].ptr : 0;
}
uint64_t tn_env_value_len(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_envc ? (uint64_t)tn_proc_env_values[i].len : 0;
}

/* The exact form (section 2.18): raw bytes on POSIX, WTF-8 on Windows. */
uint64_t tn_process_arg_raw_ptr(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_argc ? (uint64_t)(uintptr_t)tn_proc_args_raw[i].ptr : 0;
}
uint64_t tn_process_arg_raw_len(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_argc ? (uint64_t)tn_proc_args_raw[i].len : 0;
}
uint64_t tn_env_name_raw_ptr(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_envc ? (uint64_t)(uintptr_t)tn_proc_env_names_raw[i].ptr : 0;
}
uint64_t tn_env_name_raw_len(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_envc ? (uint64_t)tn_proc_env_names_raw[i].len : 0;
}
uint64_t tn_env_value_raw_ptr(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_envc ? (uint64_t)(uintptr_t)tn_proc_env_values_raw[i].ptr : 0;
}
uint64_t tn_env_value_raw_len(uint64_t i) {
    tn_proc_ensure();
    return i < tn_proc_envc ? (uint64_t)tn_proc_env_values_raw[i].len : 0;
}

/* The index plus one of the variable called `name` (UTF-8, `len` bytes), or 0 when there is none or
   the name is not a valid variable name (empty, containing `=` or NUL). Windows compares
   names case-insensitively, other targets exactly. */
uint64_t tn_env_find(uint64_t name_ptr, uint64_t name_len) {
    const char* name = (const char*)(uintptr_t)name_ptr;
    size_t n = (size_t)name_len;
    size_t i;
    size_t k;
    tn_proc_ensure();
    if (n == 0 || !name) return 0;
    for (k = 0; k < n; k++) {
        if (name[k] == '=' || name[k] == 0) return 0;
    }
    for (i = 0; i < tn_proc_envc; i++) {
        const tn_os_text* have = &tn_proc_env_names[i];
#if !defined(_WIN32)
        if (have->len != n) continue;
#endif
#if defined(_WIN32)
        {
            wchar_t* a = (wchar_t*)tn_os_xmalloc((n + 1) * sizeof(wchar_t));
            wchar_t* b = (wchar_t*)tn_os_xmalloc((have->len + 1) * sizeof(wchar_t));
            int na = MultiByteToWideChar(CP_UTF8, 0, name, (int)n, a, (int)n);
            int nb = have->len ? MultiByteToWideChar(CP_UTF8, 0, have->ptr, (int)have->len, b, (int)have->len) : 0;
            int equal = na > 0 && nb > 0 &&
                CompareStringOrdinal(a, na, b, nb, TRUE) == CSTR_EQUAL;
            free(a);
            free(b);
            if (equal) return (uint64_t)i + 1;
        }
#else
        if (memcmp(have->ptr, name, n) == 0) return (uint64_t)i + 1;
#endif
    }
    return 0;
}

/* The working directory, read at the call and kept in a per-thread buffer. Returns its byte
   length (0 when the OS cannot report it); `tn_cwd_ptr` is the buffer. */
#if defined(__unix__) || defined(__APPLE__)
#include <unistd.h>
#endif
static _Thread_local tn_os_text tn_cwd_text = { 0, 0 };
uint64_t tn_cwd_fetch(void) {
    free(tn_cwd_text.ptr);
    tn_cwd_text.ptr = 0;
    tn_cwd_text.len = 0;
#if defined(_WIN32)
    {
        DWORD need = GetCurrentDirectoryW(0, 0);
        if (need > 0) {
            wchar_t* w = (wchar_t*)tn_os_xmalloc((size_t)need * sizeof(wchar_t));
            DWORD got = GetCurrentDirectoryW(need, w);
            if (got > 0 && got < need) tn_cwd_text = tn_os_utf8_from_wide(w, (size_t)got);
            free(w);
        }
    }
#elif defined(__unix__) || defined(__APPLE__)
    {
        size_t cap = 256;
        for (;;) {
            char* buf = (char*)tn_os_xmalloc(cap);
            if (getcwd(buf, cap)) {
                tn_cwd_text = tn_os_utf8_lossy((const unsigned char*)buf, strlen(buf));
                free(buf);
                break;
            }
            free(buf);
            if (cap >= 65536) break;
            cap *= 2;
        }
    }
#endif
    return (uint64_t)tn_cwd_text.len;
}
uint64_t tn_cwd_ptr(void) {
    return (uint64_t)(uintptr_t)tn_cwd_text.ptr;
}

/* The working directory in the exact form (section 2.18): the byte length, 0 when unavailable;
   `tn_cwd_raw_ptr` is the per-thread buffer. */
static _Thread_local tn_os_text tn_cwd_raw_text = { 0, 0 };
uint64_t tn_cwd_fetch_raw(void) {
    free(tn_cwd_raw_text.ptr);
    tn_cwd_raw_text.ptr = 0;
    tn_cwd_raw_text.len = 0;
#if defined(_WIN32)
    {
        DWORD need = GetCurrentDirectoryW(0, 0);
        if (need > 0) {
            wchar_t* w = (wchar_t*)tn_os_xmalloc((size_t)need * sizeof(wchar_t));
            DWORD got = GetCurrentDirectoryW(need, w);
            if (got > 0 && got < need) tn_cwd_raw_text = tn_os_wtf8_text(w, (size_t)got);
            free(w);
        }
    }
#elif defined(__unix__) || defined(__APPLE__)
    {
        size_t cap = 256;
        for (;;) {
            char* buf = (char*)tn_os_xmalloc(cap);
            if (getcwd(buf, cap)) {
                tn_cwd_raw_text = tn_os_raw_copy((const unsigned char*)buf, strlen(buf));
                free(buf);
                break;
            }
            free(buf);
            if (cap >= 65536) break;
            cap *= 2;
        }
    }
#endif
    return (uint64_t)tn_cwd_raw_text.len;
}
uint64_t tn_cwd_raw_ptr(void) {
    return (uint64_t)(uintptr_t)tn_cwd_raw_text.ptr;
}

/* The directory that contains the running executable, in the exact form (Phase 44 section 26
   item 6): the byte length, 0 when the OS cannot say. Windows asks for the module file name;
   Linux reads `/proc/self/exe` (links resolved). Never `argv[0]`. `tn_exe_dir_raw_ptr` is the
   per-thread buffer. */
static _Thread_local tn_os_text tn_exe_dir_text = { 0, 0 };
uint64_t tn_exe_dir_fetch_raw(void) {
    free(tn_exe_dir_text.ptr);
    tn_exe_dir_text.ptr = 0;
    tn_exe_dir_text.len = 0;
#if defined(_WIN32)
    {
        size_t cap = 512;
        for (;;) {
            wchar_t* w = (wchar_t*)tn_os_xmalloc(cap * sizeof(wchar_t));
            DWORD got = GetModuleFileNameW(0, w, (DWORD)cap);
            if (got == 0) { free(w); break; }
            if ((size_t)got < cap) {
                size_t end = (size_t)got;
                while (end > 0 && w[end - 1] != 92 && w[end - 1] != 47) end--;
                if (end > 1) tn_exe_dir_text = tn_os_wtf8_text(w, end - 1);
                free(w);
                break;
            }
            free(w);
            if (cap >= 65536) break;
            cap *= 2;
        }
    }
#elif defined(__linux__)
    {
        size_t cap = 512;
        for (;;) {
            char* buf = (char*)tn_os_xmalloc(cap);
            ssize_t got = readlink("/proc/self/exe", buf, cap);
            if (got > 0 && (size_t)got < cap) {
                size_t end = (size_t)got;
                while (end > 0 && buf[end - 1] != '/') end--;
                if (end > 1) tn_exe_dir_text = tn_os_raw_copy((const unsigned char*)buf, end - 1);
                else if (end == 1) tn_exe_dir_text = tn_os_raw_copy((const unsigned char*)"/", 1);
                free(buf);
                break;
            }
            free(buf);
            if (got <= 0 || cap >= 65536) break;
            cap *= 2;
        }
    }
#endif
    return (uint64_t)tn_exe_dir_text.len;
}
uint64_t tn_exe_dir_raw_ptr(void) {
    return (uint64_t)(uintptr_t)tn_exe_dir_text.ptr;
}

/* --- Standard streams and the OS error code (Phase 51 section 2.11) ---------------
   `std.stdio` reads standard input and writes standard output and error through these
   functions. Each returns the byte count and reports a failure out of band: a call clears the
   per-thread failure flag, a failing call sets it (`tn_os_failed`) together with the OS code
   (`tn_os_last_code`), so a count never has to double as an error. Standard output and error go
   through the same C streams as `print`, so output from both keeps its order; they are text-mode
   streams on Windows, as `print` is. Standard input is read with the OS primitive (no CRLF
   translation, short reads) and the read is a blocking region, so it never holds up a collection
   started by another thread. End of input (a closed pipe included) is a read of zero bytes. */
static _Thread_local int32_t tn_os_code_value = 0;
static _Thread_local int tn_os_failed_flag = 0;
int32_t tn_os_last_code(void) { return tn_os_code_value; }
uint64_t tn_os_failed(void) { return (uint64_t)tn_os_failed_flag; }
static void tn_os_ok(void) { tn_os_failed_flag = 0; }
static void tn_os_fail(int32_t code) {
    tn_os_failed_flag = 1;
    tn_os_code_value = code;
}

#if defined(_WIN32)
static uint64_t tn_stdin_read_raw(void* dest, uint64_t cap) {
    HANDLE h = GetStdHandle(STD_INPUT_HANDLE);
    DWORD got = 0;
    DWORD want = cap > 0x40000000u ? 0x40000000u : (DWORD)cap;
    if (h == 0) return 0; /* a process without standard input reads end of input */
    if (h == INVALID_HANDLE_VALUE) {
        tn_os_fail((int32_t)GetLastError());
        return 0;
    }
    if (!ReadFile(h, dest, want, &got, 0)) {
        DWORD e = GetLastError();
        if (e == ERROR_BROKEN_PIPE || e == ERROR_HANDLE_EOF) return 0;
        tn_os_fail((int32_t)e);
        return 0;
    }
    return (uint64_t)got;
}
#elif defined(__unix__) || defined(__APPLE__)
static uint64_t tn_stdin_read_raw(void* dest, uint64_t cap) {
    for (;;) {
        ssize_t r = read(0, dest, (size_t)cap);
        if (r >= 0) return (uint64_t)r;
        if (errno == EINTR) continue;
        tn_os_fail((int32_t)errno);
        return 0;
    }
}
#else
static uint64_t tn_stdin_read_raw(void* dest, uint64_t cap) {
    (void)dest;
    (void)cap;
    tn_os_fail(-1);
    return 0;
}
#endif

/* Reads at most `cap` bytes into `dest` from standard input. `fd` is 0. */
uint64_t tn_stdio_read(uint64_t fd, uint64_t dest, uint64_t cap) {
    uint64_t got = 0;
    (void)fd;
    tn_os_ok();
    if (cap == 0) return 0;
    TN_GC_BLOCKING(got = tn_stdin_read_raw((void*)(uintptr_t)dest, cap));
    return got;
}

/* Writes `len` bytes at `src` to standard output (`fd` 1) or standard error (`fd` 2). */
uint64_t tn_stdio_write(uint64_t fd, uint64_t src, uint64_t len) {
    FILE* stream = fd == 2 ? stderr : stdout;
    size_t put = 0;
    tn_os_ok();
    if (len == 0) return 0;
    errno = 0;
    TN_GC_BLOCKING(put = fwrite((const void*)(uintptr_t)src, 1, (size_t)len, stream));
    if (put != (size_t)len) tn_os_fail((int32_t)(errno ? errno : -1));
    return (uint64_t)put;
}

/* Flushes standard output (`fd` 1) or standard error (`fd` 2). Returns 0; failure is the flag. */
uint64_t tn_stdio_flush(uint64_t fd) {
    FILE* stream = fd == 2 ? stderr : stdout;
    tn_os_ok();
    errno = 0;
    TN_GC_BLOCKING(if (fflush(stream) != 0) tn_os_fail((int32_t)(errno ? errno : -1)));
    return 0;
}

/* --- The OS file layer (Phase 51 I2; design OS-D3, OS-D6, OS-D8) --------------------
   The functions the file resources of `std.fs` will call. They take a directory handle and
   ONE name component: a path is split by the library (I3), never here, so no function joins
   text and every open is relative to a handle that was itself obtained from the root.

   A call returns an `i64`: `>= 0` is the result (a handle, a byte count, `0` for success),
   `< 0` is `-(kind)` of the closed set below. The raw OS code of the failure (an NTSTATUS or a
   Win32 error on Windows, `errno` elsewhere) is `tn_os_last_code()`, and `tn_os_failed()` is set
   too, so the stdio helpers and these share one error channel. A handle is the OS handle
   (a file descriptor on POSIX) as a non-negative integer; there is no handle table.

   The cursor is the library's, not the OS's: every transfer carries an explicit offset
   (`ReadFile`/`WriteFile` with an `OVERLAPPED` offset on a synchronous handle; `pread`/`pwrite`),
   so reading at an offset never disturbs another operation. The write offset `UINT64_MAX`
   means "append"; a handle opened with `TN_OS_APPEND` carries only the append right on Windows
   (`FILE_APPEND_DATA`), so an offset can never overwrite earlier bytes. A reparse point (symlink,
   junction, mount point) met while opening is refused as `EscapesRoot` (v1 rejects every one;
   POSIX uses `O_NOFOLLOW`). Every call that may block runs in a blocking region (OS-D4).
   The layer allocates only C scratch memory that it frees before returning (invariant 7). */
#define TN_OS_READ 1
#define TN_OS_WRITE 2
#define TN_OS_APPEND 4
#define TN_OS_CREATE 8
#define TN_OS_CREATE_NEW 16
#define TN_OS_TRUNCATE 32
#define TN_OS_DIRECTORY 64

enum {
    TN_OSK_INVALID_PATH = 1,
    TN_OSK_NOT_FOUND = 2,
    TN_OSK_PERMISSION_DENIED = 3,
    TN_OSK_ALREADY_EXISTS = 4,
    TN_OSK_NOT_A_DIRECTORY = 5,
    TN_OSK_IS_A_DIRECTORY = 6,
    TN_OSK_DIRECTORY_NOT_EMPTY = 7,
    TN_OSK_NO_SPACE = 8,
    TN_OSK_ESCAPES_ROOT = 9,
    TN_OSK_UNSUPPORTED = 10,
    TN_OSK_INVALID_MODE = 11,
    TN_OSK_OTHER = 12,
    TN_OSK_BROKEN_PIPE = 13
};

static int64_t tn_os_err(int kind, int32_t code) {
    tn_os_fail(code);
    return -(int64_t)kind;
}

/* Phase 51 section 2.39: the fault-injection variant, compiled only when the build defines
   `TN_OS_FAULTS` (the compiler does so under `TN_TEST_OS_FAULTS=1`). It counts the file and watcher
   closes and, when the matching variable is `1` at run time, fails a write before it happens or
   reports a failure after a close that did happen. A normal build contains none of this. */
#ifdef TN_OS_FAULTS
static int64_t tn_fault_closes = 0;
static int64_t tn_fault_watch_closes = 0;
int64_t tn_os_fault_closes(void) { return tn_fault_closes; }
int64_t tn_os_fault_watch_closes(void) { return tn_fault_watch_closes; }
static int tn_fault_on(const char* name) {
    const char* v = getenv(name);
    return v && v[0] == '1';
}
#define TN_FAULT_CLOSE_ENTER() (tn_fault_closes++)
#define TN_FAULT_CLOSE_RESULT(r) ((r) == 0 && tn_fault_on("TN_OS_FAULT_CLOSE") ? tn_os_err(TN_OSK_OTHER, 77) : (r))
#define TN_FAULT_WRITE() do { if (tn_fault_on("TN_OS_FAULT_WRITE")) return tn_os_err(TN_OSK_NO_SPACE, 28); } while (0)
#define TN_FAULT_WATCH_CLOSE(r) (tn_fault_watch_closes++, (r) == 0 && tn_fault_on("TN_OS_FAULT_WATCH_CLOSE") ? tn_os_err(TN_OSK_OTHER, 5) : (r))
#else
#define TN_FAULT_CLOSE_ENTER() ((void)0)
#define TN_FAULT_CLOSE_RESULT(r) (r)
#define TN_FAULT_WRITE() ((void)0)
#define TN_FAULT_WATCH_CLOSE(r) (r)
#endif

/* The stored text of a symbolic link (Phase 51 section 2.31 item 4): relative (no root and no drive
   prefix), no NUL, and, counting its `..` components lexically from the directory that holds the link,
   never above that directory. `/` separates on every target and `\` also on Windows. */
static int tn_os_link_target_ok(const unsigned char* t, size_t n) {
    size_t i = 0;
    long depth = 0;
    if (n == 0 || n > 32768) return 0;
    if (t[0] == '/') return 0;
#if defined(_WIN32)
    if (t[0] == '\\') return 0;
    if (n >= 2 && t[1] == ':') return 0;
#endif
    for (i = 0; i < n; i++) if (t[i] == 0) return 0;
    i = 0;
    while (i < n) {
        size_t start = i;
        while (i < n && t[i] != '/'
#if defined(_WIN32)
               && t[i] != '\\'
#endif
        ) i++;
        if (i - start == 2 && t[start] == '.' && t[start + 1] == '.') {
            if (--depth < 0) return 0;
        } else if (i - start > 0 && !(i - start == 1 && t[start] == '.')) {
            depth++;
        }
        i++;
    }
    return 1;
}

/* One component: not empty, not `.` or `..`, no NUL, no `/`, and on Windows no `\` or `:`. */
static int tn_os_component_ok(const unsigned char* s, size_t n) {
    size_t i;
    if (n == 0 || n > 4096) return 0;
    if (n == 1 && s[0] == '.') return 0;
    if (n == 2 && s[0] == '.' && s[1] == '.') return 0;
    for (i = 0; i < n; i++) {
        if (s[i] == 0 || s[i] == '/') return 0;
#if defined(_WIN32)
        if (s[i] == '\\' || s[i] == ':') return 0;
#endif
    }
    return 1;
}

/* The open flags, validated the same way on every target. Returns 0 when valid. */
static int tn_os_flags_ok(uint64_t flags) {
    if (flags & TN_OS_DIRECTORY) {
        return (flags & (TN_OS_WRITE | TN_OS_APPEND | TN_OS_CREATE | TN_OS_CREATE_NEW | TN_OS_TRUNCATE)) == 0;
    }
    if (!(flags & (TN_OS_READ | TN_OS_WRITE | TN_OS_APPEND))) return 0;
    if ((flags & TN_OS_TRUNCATE) && (!(flags & TN_OS_WRITE) || (flags & TN_OS_APPEND))) return 0;
    if ((flags & (TN_OS_CREATE | TN_OS_CREATE_NEW)) && !(flags & (TN_OS_WRITE | TN_OS_APPEND))) return 0;
    return 1;
}

/* A growable C scratch buffer for the directory listing (`read_dir`); freed by the caller.
   The provider allocates only this kind of memory, freed before it returns (invariant 7). */
typedef struct { unsigned char* data; size_t len, cap; } tn_os_bytes;

static int tn_os_bytes_reserve(tn_os_bytes* b, size_t extra) {
    size_t need = b->len + extra;
    size_t cap;
    unsigned char* grown;
    if (need <= b->cap) return 1;
    cap = b->cap ? b->cap : 1024;
    while (cap < need) {
        if (cap > ((size_t)-1) / 2) return 0;
        cap *= 2;
    }
    grown = (unsigned char*)realloc(b->data, cap);
    if (!grown) return 0;
    b->data = grown;
    b->cap = cap;
    return 1;
}

int64_t tn_clock_monotonic_ns(void);

/* A seed for temporary file names (Phase 51 section 2.43): the monotonic clock, a per-process
   counter and the address of a stack slot, mixed by splitmix64. The names need not be secret:
   a temporary file is created exclusively and no link is followed, so a guessed name can only
   make one attempt fail and be retried. */
uint64_t tn_os_temp_seed(void) {
    static uint64_t counter = 0;
    int marker = 0;
    uint64_t z = (uint64_t)tn_clock_monotonic_ns();
    z ^= __atomic_add_fetch(&counter, 0x9E3779B97F4A7C15ULL, __ATOMIC_RELAXED);
    z ^= (uint64_t)(uintptr_t)&marker << 16;
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ULL;
    z = (z ^ (z >> 27)) * 0x94D049BB133111EBULL;
    return z ^ (z >> 31);
}

#if defined(_WIN32)
typedef struct { USHORT Length; USHORT MaximumLength; PWSTR Buffer; } tn_nt_ustring;
typedef struct {
    ULONG Length;
    HANDLE RootDirectory;
    tn_nt_ustring* ObjectName;
    ULONG Attributes;
    PVOID SecurityDescriptor;
    PVOID SecurityQualityOfService;
} tn_nt_objattr;
typedef struct {
    union { LONG Status; PVOID Pointer; } u;
    ULONG_PTR Information;
} tn_nt_iosb;
typedef LONG (NTAPI *tn_nt_create_fn)(PHANDLE, ACCESS_MASK, tn_nt_objattr*, tn_nt_iosb*,
                                      PLARGE_INTEGER, ULONG, ULONG, ULONG, ULONG, PVOID, ULONG);
typedef LONG (NTAPI *tn_nt_set_fn)(HANDLE, tn_nt_iosb*, PVOID, ULONG, ULONG);
static tn_nt_create_fn tn_nt_create_ptr = 0;
static int tn_nt_create_loaded = 0;
static tn_nt_set_fn tn_nt_set_ptr = 0;
static int tn_nt_set_loaded = 0;

/* `NtCreateFile` is the only call that resolves a name against a directory handle without
   joining text, so it is looked up in `ntdll.dll` (always loaded) instead of linking an import
   library. */
static tn_nt_create_fn tn_nt_create_resolve(void) {
    if (!tn_nt_create_loaded) {
        HMODULE m = GetModuleHandleW(L"ntdll.dll");
        tn_nt_create_ptr = m ? (tn_nt_create_fn)(void*)GetProcAddress(m, "NtCreateFile") : 0;
        tn_nt_create_loaded = 1;
    }
    return tn_nt_create_ptr;
}

/* `SetFileInformationByHandle(FileRenameInfo)` refuses the relative form here (it reports
   ERROR_INVALID_PARAMETER whatever the buffer), while `NtSetInformationFile` is the call the
   relative `RootDirectory` form is specified on. It is resolved the same way. */
static tn_nt_set_fn tn_nt_set_resolve(void) {
    if (!tn_nt_set_loaded) {
        HMODULE m = GetModuleHandleW(L"ntdll.dll");
        tn_nt_set_ptr = m ? (tn_nt_set_fn)(void*)GetProcAddress(m, "NtSetInformationFile") : 0;
        tn_nt_set_loaded = 1;
    }
    return tn_nt_set_ptr;
}

static int tn_os_kind_nt(unsigned long s) {
    switch (s) {
    case 0xC0000034UL: case 0xC000003AUL: case 0xC000000FUL: return TN_OSK_NOT_FOUND;
    case 0xC0000022UL: case 0xC0000056UL: case 0xC0000043UL: return TN_OSK_PERMISSION_DENIED;
    case 0xC0000035UL: return TN_OSK_ALREADY_EXISTS;
    case 0xC0000103UL: return TN_OSK_NOT_A_DIRECTORY;
    case 0xC00000BAUL: return TN_OSK_IS_A_DIRECTORY;
    case 0xC0000101UL: return TN_OSK_DIRECTORY_NOT_EMPTY;
    case 0xC000007FUL: return TN_OSK_NO_SPACE;
    case 0xC0000033UL: case 0xC000003BUL: return TN_OSK_INVALID_PATH;
    case 0xC000014BUL: return TN_OSK_BROKEN_PIPE; /* STATUS_PIPE_BROKEN */
    default: return TN_OSK_OTHER;
    }
}

static int tn_os_kind_win32(unsigned long e) {
    switch (e) {
    case 2: case 3: return TN_OSK_NOT_FOUND;
    case 5: case 1314: return TN_OSK_PERMISSION_DENIED; /* 1314: the symbolic-link privilege is not held */
    case 109: case 232: return TN_OSK_BROKEN_PIPE;      /* ERROR_BROKEN_PIPE, ERROR_NO_DATA */
    case 80: case 183: return TN_OSK_ALREADY_EXISTS;
    case 267: return TN_OSK_NOT_A_DIRECTORY;
    case 145: return TN_OSK_DIRECTORY_NOT_EMPTY;
    case 39: case 112: return TN_OSK_NO_SPACE;
    case 50: return TN_OSK_UNSUPPORTED;
    case 123: case 161: return TN_OSK_INVALID_PATH;
    default: return TN_OSK_OTHER;
    }
}

/* WTF-8 to UTF-16: UTF-8 that also carries unpaired surrogates (3-byte sequences in
   D800-DFFF), so every Windows name round-trips. Returns a malloc'd, NUL-terminated buffer, or
   0 for a malformed sequence. */
static wchar_t* tn_os_wide_from_wtf8(const unsigned char* s, size_t n, size_t* out_len) {
    wchar_t* w = (wchar_t*)malloc((n + 1) * sizeof(wchar_t));
    size_t i = 0, o = 0, k;
    if (!w) return 0;
    while (i < n) {
        unsigned long c = s[i];
        size_t extra;
        if (c < 0x80) extra = 0;
        else if (c >= 0xC2 && c <= 0xDF) { extra = 1; c &= 0x1F; }
        else if (c >= 0xE0 && c <= 0xEF) { extra = 2; c &= 0x0F; }
        else if (c >= 0xF0 && c <= 0xF4) { extra = 3; c &= 0x07; }
        else { free(w); return 0; }
        if (i + extra >= n) { free(w); return 0; }
        for (k = 1; k <= extra; k++) {
            if ((s[i + k] & 0xC0) != 0x80) { free(w); return 0; }
            c = (c << 6) | (unsigned long)(s[i + k] & 0x3F);
        }
        i += extra + 1;
        if ((extra == 2 && c < 0x800) || (extra == 3 && (c < 0x10000 || c > 0x10FFFF))) {
            free(w);
            return 0;
        }
        if (c >= 0x10000) {
            c -= 0x10000;
            w[o++] = (wchar_t)(0xD800 + (c >> 10));
            w[o++] = (wchar_t)(0xDC00 + (c & 0x3FF));
        } else {
            w[o++] = (wchar_t)c;
        }
    }
    w[o] = 0;
    *out_len = o;
    return w;
}

/* A host path of 240 units or more is made absolute and normalized (`GetFullPathNameW`) and
   given the verbatim prefix, so it is not cut at MAX_PATH. A path that already has the prefix,
   or a shorter one, is returned as it is. Takes ownership of `w` and returns the buffer to use
   (0 when the system cannot allocate). */
static wchar_t* tn_os_long_path(wchar_t* w, size_t wn) {
    static const wchar_t verbatim[] = { L'\\', L'\\', L'?', L'\\', 0 };
    static const wchar_t verbatim_unc[] = { L'\\', L'\\', L'?', L'\\', L'U', L'N', L'C', L'\\', 0 };
    DWORD need;
    wchar_t* full;
    wchar_t* out;
    size_t prefix, body;
    int unc;
    if (wn < 240) return w;
    if (wn >= 4 && w[0] == L'\\' && w[1] == L'\\' && w[2] == L'?' && w[3] == L'\\') return w;
    need = GetFullPathNameW(w, 0, 0, 0);
    if (need == 0) return w;
    full = (wchar_t*)malloc(((size_t)need + 1) * sizeof(wchar_t));
    if (!full) { free(w); return 0; }
    if (GetFullPathNameW(w, need + 1, full, 0) == 0) { free(full); return w; }
    free(w);
    unc = full[0] == L'\\' && full[1] == L'\\';
    prefix = unc ? 8 : 4;
    body = wcslen(full) - (unc ? 2 : 0);
    out = (wchar_t*)malloc((prefix + body + 1) * sizeof(wchar_t));
    if (!out) { free(full); return 0; }
    memcpy(out, unc ? verbatim_unc : verbatim, prefix * sizeof(wchar_t));
    memcpy(out + prefix, full + (unc ? 2 : 0), (body + 1) * sizeof(wchar_t));
    free(full);
    return out;
}

/* Opens the host directory `path` (WTF-8) once, as the root of a confined scope. The host path
   is the caller's authority, so a link in it is followed. */
int64_t tn_os_open_host_dir(uint64_t path, uint64_t len) {
    size_t wn = 0;
    wchar_t* w;
    HANDLE h;
    BY_HANDLE_FILE_INFORMATION info;
    tn_os_ok();
    if (len == 0 || len > 32768) return tn_os_err(TN_OSK_INVALID_PATH, 0);
    w = tn_os_wide_from_wtf8((const unsigned char*)(uintptr_t)path, (size_t)len, &wn);
    if (!w) return tn_os_err(TN_OSK_INVALID_PATH, 0);
    w = tn_os_long_path(w, wn);
    if (!w) return tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY);
    TN_GC_BLOCKING(h = CreateFileW(w, FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
                                   FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 0,
                                   OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, 0));
    free(w);
    if (h == INVALID_HANDLE_VALUE) {
        DWORD e = GetLastError();
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    if (!GetFileInformationByHandle(h, &info) || !(info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) {
        CloseHandle(h);
        return tn_os_err(TN_OSK_NOT_A_DIRECTORY, 0);
    }
    return (int64_t)(intptr_t)h;
}

/* Opens `name` (one component) under the directory handle `dir` with the access, disposition
   and options an operation needs. A symlink, junction or mount point is opened itself and then
   refused as `EscapesRoot`, so it is never followed. */
static int64_t tn_os_nt_open_link(int64_t dir, uint64_t name, uint64_t name_len, ACCESS_MASK access,
                                  ULONG disp, ULONG opts, int allow_link) {
    tn_nt_create_fn create;
    tn_nt_ustring us;
    tn_nt_objattr oa;
    tn_nt_iosb iosb;
    BY_HANDLE_FILE_INFORMATION info;
    HANDLE h = 0;
    wchar_t* w;
    size_t wn = 0;
    LONG st = 0;
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    create = tn_nt_create_resolve();
    if (!create) return tn_os_err(TN_OSK_UNSUPPORTED, 0);
    w = tn_os_wide_from_wtf8((const unsigned char*)(uintptr_t)name, (size_t)name_len, &wn);
    if (!w) return tn_os_err(TN_OSK_INVALID_PATH, 0);
    us.Length = (USHORT)(wn * 2);
    us.MaximumLength = us.Length;
    us.Buffer = w;
    oa.Length = (ULONG)sizeof(oa);
    oa.RootDirectory = (HANDLE)(intptr_t)dir;
    oa.ObjectName = &us;
    oa.Attributes = 0x40UL; /* OBJ_CASE_INSENSITIVE */
    oa.SecurityDescriptor = 0;
    oa.SecurityQualityOfService = 0;
    memset(&iosb, 0, sizeof(iosb));
    TN_GC_BLOCKING(st = create(&h, access, &oa, &iosb, 0, 0x80UL,
                               FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, disp, opts, 0, 0));
    free(w);
    if (st < 0) return tn_os_err(tn_os_kind_nt((unsigned long)(ULONG)st), (int32_t)st);
    if (!GetFileInformationByHandle(h, &info) ||
        (!allow_link && (info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT))) {
        CloseHandle(h);
        return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
    }
    return (int64_t)(intptr_t)h;
}

/* The ordinary open: a reparse point met is `EscapesRoot`. */
static int64_t tn_os_nt_open(int64_t dir, uint64_t name, uint64_t name_len, ACCESS_MASK access,
                             ULONG disp, ULONG opts) {
    return tn_os_nt_open_link(dir, name, name_len, access, disp, opts, 0);
}

/* Section 2.48: a creation mode is a POSIX permission set; Windows has none to apply. */
int64_t tn_os_open_mode(int64_t dir, uint64_t name, uint64_t name_len, uint64_t flags, uint64_t perm) {
    (void)dir; (void)name; (void)name_len; (void)flags; (void)perm;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}

/* Opens `name` (one component) under the directory handle `dir`. */
int64_t tn_os_open(int64_t dir, uint64_t name, uint64_t name_len, uint64_t flags) {
    ACCESS_MASK access = SYNCHRONIZE | FILE_READ_ATTRIBUTES;
    ULONG disp, opts;
    int want_dir = (flags & TN_OS_DIRECTORY) != 0;
    tn_os_ok();
    if (!tn_os_flags_ok(flags)) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    if (want_dir) {
        access |= FILE_LIST_DIRECTORY | FILE_TRAVERSE;
    } else {
        if (flags & TN_OS_READ) access |= FILE_READ_DATA | FILE_READ_EA;
        if (flags & TN_OS_APPEND) {
            access |= FILE_APPEND_DATA | FILE_WRITE_ATTRIBUTES | FILE_WRITE_EA;
        } else if (flags & TN_OS_WRITE) {
            access |= FILE_WRITE_DATA | FILE_APPEND_DATA | FILE_WRITE_ATTRIBUTES | FILE_WRITE_EA;
        }
    }
    if (flags & TN_OS_CREATE_NEW) disp = 2;                                   /* FILE_CREATE */
    else if ((flags & TN_OS_CREATE) && (flags & TN_OS_TRUNCATE)) disp = 5;    /* FILE_OVERWRITE_IF */
    else if (flags & TN_OS_CREATE) disp = 3;                                  /* FILE_OPEN_IF */
    else if (flags & TN_OS_TRUNCATE) disp = 4;                                /* FILE_OVERWRITE */
    else disp = 1;                                                            /* FILE_OPEN */
    /* FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_REPARSE_POINT | directory/non-directory */
    opts = 0x20UL | 0x00200000UL | (want_dir ? 0x1UL : 0x40UL);
    return tn_os_nt_open(dir, name, name_len, access, disp, opts);
}

/* Reads at most `cap` bytes at `offset`. A count of 0 for a non-empty request is the end. */
int64_t tn_os_read_at(int64_t handle, uint64_t offset, uint64_t dest, uint64_t cap) {
    OVERLAPPED ov;
    DWORD got = 0;
    BOOL ok = FALSE;
    DWORD want = cap > 0x40000000u ? 0x40000000u : (DWORD)cap;
    tn_os_ok();
    if (cap == 0) return 0;
    memset(&ov, 0, sizeof(ov));
    ov.Offset = (DWORD)(offset & 0xFFFFFFFFu);
    ov.OffsetHigh = (DWORD)(offset >> 32);
    TN_GC_BLOCKING(ok = ReadFile((HANDLE)(intptr_t)handle, (void*)(uintptr_t)dest, want, &got, &ov));
    if (!ok) {
        DWORD e = GetLastError();
        if (e == ERROR_HANDLE_EOF) return 0;
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return (int64_t)got;
}

/* Writes at `offset`, or appends when `offset` is UINT64_MAX. Returns the bytes accepted. */
int64_t tn_os_write_at(int64_t handle, uint64_t offset, uint64_t src, uint64_t len) {
    OVERLAPPED ov;
    DWORD put = 0;
    BOOL ok = FALSE;
    TN_FAULT_WRITE();
    DWORD want = len > 0x40000000u ? 0x40000000u : (DWORD)len;
    tn_os_ok();
    if (len == 0) return 0;
    memset(&ov, 0, sizeof(ov));
    if (offset == UINT64_MAX) {
        ov.Offset = 0xFFFFFFFFu;
        ov.OffsetHigh = 0xFFFFFFFFu;
    } else {
        ov.Offset = (DWORD)(offset & 0xFFFFFFFFu);
        ov.OffsetHigh = (DWORD)(offset >> 32);
    }
    TN_GC_BLOCKING(ok = WriteFile((HANDLE)(intptr_t)handle, (const void*)(uintptr_t)src, want, &put, &ov));
    if (!ok) {
        DWORD e = GetLastError();
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return (int64_t)put;
}

int64_t tn_os_close(int64_t handle) {
    tn_os_ok();
    TN_FAULT_CLOSE_ENTER();
    if (!CloseHandle((HANDLE)(intptr_t)handle)) {
        DWORD e = GetLastError();
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return TN_FAULT_CLOSE_RESULT(0);
}

/* Phase 51 section 2.33 item 6: another handle to the same directory object with its own enumeration
   state (a duplicated handle shares the query position), not inherited by a child process. */
int64_t tn_os_reopen(int64_t handle) {
    tn_nt_create_fn create;
    tn_nt_ustring us;
    tn_nt_objattr oa;
    tn_nt_iosb iosb;
    HANDLE h = 0;
    LONG st = 0;
    tn_os_ok();
    create = tn_nt_create_resolve();
    if (!create) return tn_os_err(TN_OSK_UNSUPPORTED, 0);
    /* An empty name relative to a directory handle opens that same directory object anew. */
    us.Length = 0;
    us.MaximumLength = 0;
    us.Buffer = 0;
    oa.Length = (ULONG)sizeof(oa);
    oa.RootDirectory = (HANDLE)(intptr_t)handle;
    oa.ObjectName = &us;
    oa.Attributes = 0x40UL; /* OBJ_CASE_INSENSITIVE; no OBJ_INHERIT, so nothing is inherited */
    oa.SecurityDescriptor = 0;
    oa.SecurityQualityOfService = 0;
    memset(&iosb, 0, sizeof(iosb));
    /* FILE_OPEN; FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_REPARSE_POINT */
    TN_GC_BLOCKING(st = create(&h, FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE, &oa,
                               &iosb, 0, 0x80UL, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, 1,
                               0x1UL | 0x20UL | 0x00200000UL, 0, 0));
    if (st < 0) return tn_os_err(tn_os_kind_nt((unsigned long)(ULONG)st), (int32_t)st);
    return (int64_t)(intptr_t)h;
}

/* Fills four words at `out`: size in bytes, kind (1 file, 2 directory, 3 other), the
   modification time in nanoseconds since the Unix epoch (signed), and flags (bit 0 read-only). */
/* 1 file, 2 directory, 3 other, 4 link: a symbolic link or a mount point (a junction) by its reparse
   tag; any other reparse point (a cloud placeholder, say) is "other". */
static int tn_os_kind_of_handle(HANDLE h, DWORD attrs) {
    if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) {
        FILE_ATTRIBUTE_TAG_INFO ti;
        if (GetFileInformationByHandleEx(h, FileAttributeTagInfo, &ti, sizeof(ti)) &&
            (ti.ReparseTag == 0xA000000CUL || ti.ReparseTag == 0xA0000003UL)) {
            return 4;
        }
        return 3;
    }
    return (attrs & FILE_ATTRIBUTE_DIRECTORY) ? 2 : 1;
}

/* `wide` 0: the four words of `tn_os_stat`. `wide` 1: six words, the kind may be 4 (a link) and the
   fifth word is the permission mode (0 here: Windows has none; flag bit 1 says whether it is real). */
static int64_t tn_os_stat_fill(HANDLE h, uint64_t out, int wide) {
    BY_HANDLE_FILE_INFORMATION i;
    uint64_t* o = (uint64_t*)(uintptr_t)out;
    int64_t ticks;
    tn_os_ok();
    if (!GetFileInformationByHandle(h, &i)) {
        DWORD e = GetLastError();
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    o[0] = ((uint64_t)i.nFileSizeHigh << 32) | (uint64_t)i.nFileSizeLow;
    if (wide) {
        o[1] = (uint64_t)tn_os_kind_of_handle(h, i.dwFileAttributes);
    } else {
        o[1] = (i.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) ? 2
             : (i.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) ? 3 : 1;
    }
    ticks = (int64_t)(((uint64_t)i.ftLastWriteTime.dwHighDateTime << 32) | i.ftLastWriteTime.dwLowDateTime);
    o[2] = (uint64_t)((ticks - 116444736000000000LL) * 100);
    o[3] = (i.dwFileAttributes & FILE_ATTRIBUTE_READONLY) ? 1 : 0;
    if (wide) {
        o[4] = 0;
        ticks = (int64_t)(((uint64_t)i.ftLastAccessTime.dwHighDateTime << 32) | i.ftLastAccessTime.dwLowDateTime);
        o[5] = (uint64_t)((ticks - 116444736000000000LL) * 100); /* the access time */
    }
    return 0;
}

int64_t tn_os_stat(int64_t handle, uint64_t out) {
    return tn_os_stat_fill((HANDLE)(intptr_t)handle, out, 0);
}

int64_t tn_os_stat_x(int64_t handle, uint64_t out) {
    return tn_os_stat_fill((HANDLE)(intptr_t)handle, out, 1);
}

/* UTF-16 to WTF-8: a lone surrogate becomes its own three-byte sequence, so every Windows name
   round-trips. Returns the number of bytes the name needs; `out` receives them when `cap` is
   large enough (the caller reserves three bytes per unit plus four). */
static size_t tn_os_wtf8_from_wide(const WCHAR* w, size_t n, unsigned char* out, size_t cap) {
    size_t i = 0, o = 0;
    while (i < n) {
        unsigned long c = (unsigned long)(unsigned short)w[i++];
        unsigned char tmp[4];
        size_t k, len;
        if (c >= 0xD800 && c <= 0xDBFF && i < n) {
            unsigned long lo = (unsigned long)(unsigned short)w[i];
            if (lo >= 0xDC00 && lo <= 0xDFFF) {
                c = 0x10000 + ((c - 0xD800) << 10) + (lo - 0xDC00);
                i++;
            }
        }
        if (c < 0x80) {
            tmp[0] = (unsigned char)c;
            len = 1;
        } else if (c < 0x800) {
            tmp[0] = (unsigned char)(0xC0 | (c >> 6));
            tmp[1] = (unsigned char)(0x80 | (c & 0x3F));
            len = 2;
        } else if (c < 0x10000) {
            tmp[0] = (unsigned char)(0xE0 | (c >> 12));
            tmp[1] = (unsigned char)(0x80 | ((c >> 6) & 0x3F));
            tmp[2] = (unsigned char)(0x80 | (c & 0x3F));
            len = 3;
        } else {
            tmp[0] = (unsigned char)(0xF0 | (c >> 18));
            tmp[1] = (unsigned char)(0x80 | ((c >> 12) & 0x3F));
            tmp[2] = (unsigned char)(0x80 | ((c >> 6) & 0x3F));
            tmp[3] = (unsigned char)(0x80 | (c & 0x3F));
            len = 4;
        }
        for (k = 0; k < len; k++) {
            if (out && o + k < cap) out[o + k] = tmp[k];
        }
        o += len;
    }
    return o;
}

/* Creates one directory named `name` under `dir`. */
int64_t tn_os_create_dir(int64_t dir, uint64_t name, uint64_t name_len) {
    int64_t h;
    tn_os_ok();
    /* FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE; FILE_CREATE;
       FILE_SYNCHRONOUS_IO_NONALERT | FILE_DIRECTORY_FILE */
    h = tn_os_nt_open(dir, name, name_len,
                      FILE_LIST_DIRECTORY | FILE_TRAVERSE | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
                      2, 0x20UL | 0x1UL);
    if (h < 0) return h;
    tn_os_close(h);
    return 0;
}

/* Removes one entry (`want_dir` chooses the directory form). The entry is opened with DELETE,
   its kind is checked, and it is deleted with POSIX semantics, so a refusal (a non-empty
   directory, a read-only entry) is reported by the call itself instead of being deferred to
   the close. Opening without demanding a file or a directory keeps the link rule first: a
   reparse point is `EscapesRoot` before its kind is considered. */
static int64_t tn_os_delete(int64_t dir, uint64_t name, uint64_t name_len, int want_dir) {
    int64_t h;
    uint64_t st[8] = {0, 0, 0, 0, 0, 0, 0, 0};
    FILE_DISPOSITION_INFO_EX info;
    BOOL ok;
    tn_os_ok();
    /* A directory removal still refuses a link (`EscapesRoot`); a file removal removes a link itself
       (section 2.31 item 5), a symbolic link or a mount point, and refuses any other reparse point. */
    h = tn_os_nt_open_link(dir, name, name_len, DELETE | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
                           1 /* FILE_OPEN */, 0x20UL | 0x00200000UL, want_dir ? 0 : 1);
    if (h < 0) return h;
    if (tn_os_stat_fill((HANDLE)(intptr_t)h, (uint64_t)(uintptr_t)st, 1) < 0) {
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(TN_OSK_OTHER, 0);
    }
    if (!want_dir && st[1] == 3) {
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
    }
    if (want_dir ? st[1] != 2 : (st[1] != 1 && st[1] != 4)) {
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(want_dir ? TN_OSK_NOT_A_DIRECTORY : TN_OSK_IS_A_DIRECTORY, 0);
    }
    memset(&info, 0, sizeof(info));
    info.Flags = FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS;
    /* A child can remain delete-pending briefly after its last user handle
       closes. Retry only this directory handle, never reopen a name or
       enumerate/remove new children. Preserve the error across GC reentry. */
    DWORD e = ERROR_SUCCESS;
    TN_GC_BLOCKING({
        for (unsigned attempt = 0; ; ++attempt) {
            ok = SetFileInformationByHandle((HANDLE)(intptr_t)h, FileDispositionInfoEx,
                                            &info, (DWORD)sizeof(info));
            if (ok) break;
            e = GetLastError();
            if (!want_dir || e != ERROR_DIR_NOT_EMPTY || attempt == 3) break;
            Sleep(1u << attempt);
        }
    });
    if (!ok) {
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    CloseHandle((HANDLE)(intptr_t)h);
    return 0;
}

int64_t tn_os_remove_file(int64_t dir, uint64_t name, uint64_t name_len) {
    return tn_os_delete(dir, name, name_len, 0);
}

int64_t tn_os_remove_dir(int64_t dir, uint64_t name, uint64_t name_len) {
    return tn_os_delete(dir, name, name_len, 1);
}

/* Renames one entry: `from_name` under `from_dir` becomes `to_name` under `to_dir`. With
   `replace` 0 the destination must not exist; with 1 an existing destination is replaced in one
   step (`ReplaceIfExists`). With `link` 1 the entry keeps its name and `to_name` becomes a second
   name for it (`FileLinkInformation`, the same layout as the rename information); `replace` is 0. */
static int64_t tn_os_rename_with(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                                 int64_t to_dir, uint64_t to_name, uint64_t to_len, int replace, int link) {
    int64_t h;
    wchar_t* w;
    size_t wn = 0;
    FILE_RENAME_INFO* info;
    DWORD size;
    tn_nt_set_fn setf;
    tn_nt_iosb iosb;
    LONG st = 0;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)to_name, (size_t)to_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    setf = tn_nt_set_resolve();
    if (!setf) return tn_os_err(TN_OSK_UNSUPPORTED, 0);
    h = tn_os_nt_open(from_dir, from_name, from_len,
                      (link ? FILE_WRITE_ATTRIBUTES : DELETE) | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
                      1, 0x20UL | 0x00200000UL);
    if (h < 0) return h;
    w = tn_os_wide_from_wtf8((const unsigned char*)(uintptr_t)to_name, (size_t)to_len, &wn);
    if (!w) {
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    size = (DWORD)(sizeof(FILE_RENAME_INFO) + wn * sizeof(wchar_t));
    info = (FILE_RENAME_INFO*)malloc(size);
    if (!info) {
        free(w);
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY);
    }
    memset(info, 0, size);
    info->ReplaceIfExists = replace ? TRUE : FALSE;
    info->RootDirectory = (HANDLE)(intptr_t)to_dir;
    info->FileNameLength = (DWORD)(wn * 2);
    memcpy(info->FileName, w, wn * 2);
    free(w);
    memset(&iosb, 0, sizeof(iosb));
    TN_GC_BLOCKING(st = setf((HANDLE)(intptr_t)h, &iosb, info, size,
                             link ? 11 /* FileLinkInformation */ : 10 /* FileRenameInformation */));
    free(info);
    if (st < 0) {
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(tn_os_kind_nt((unsigned long)(ULONG)st), (int32_t)st);
    }
    CloseHandle((HANDLE)(intptr_t)h);
    return 0;
}

int64_t tn_os_rename(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                     int64_t to_dir, uint64_t to_name, uint64_t to_len) {
    return tn_os_rename_with(from_dir, from_name, from_len, to_dir, to_name, to_len, 0, 0);
}

int64_t tn_os_rename_replace(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                             int64_t to_dir, uint64_t to_name, uint64_t to_len) {
    return tn_os_rename_with(from_dir, from_name, from_len, to_dir, to_name, to_len, 1, 0);
}

/* Section 2.46: a second name for a file. */
int64_t tn_os_hard_link(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                        int64_t to_dir, uint64_t to_name, uint64_t to_len) {
    return tn_os_rename_with(from_dir, from_name, from_len, to_dir, to_name, to_len, 0, 1);
}

/* NTFS journals directory changes itself and a directory handle cannot be flushed with
   `FlushFileBuffers`, so a directory sync has nothing to do on Windows. */
int64_t tn_os_sync_dir(int64_t handle) {
    (void)handle;
    tn_os_ok();
    return 0;
}

/* `tn_os_stat` of one named entry under `dir`, without opening it for I/O. */
int64_t tn_os_stat_at(int64_t dir, uint64_t name, uint64_t name_len, uint64_t out) {
    int64_t h;
    int64_t r;
    tn_os_ok();
    h = tn_os_nt_open(dir, name, name_len, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 1,
                      0x20UL | 0x00200000UL);
    if (h < 0) return h;
    r = tn_os_stat(h, out);
    CloseHandle((HANDLE)(intptr_t)h);
    return r;
}

/* The extended `tn_os_stat_at`: six words, and with `follow` 0 a link is reported (kind 4) instead of
   refused. */
int64_t tn_os_stat_at_x(int64_t dir, uint64_t name, uint64_t name_len, uint64_t out, uint64_t follow) {
    int64_t h;
    int64_t r;
    tn_os_ok();
    h = tn_os_nt_open_link(dir, name, name_len, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 1,
                           0x20UL | 0x00200000UL, follow ? 0 : 1);
    if (h < 0) return h;
    r = tn_os_stat_fill((HANDLE)(intptr_t)h, out, 1);
    CloseHandle((HANDLE)(intptr_t)h);
    return r;
}

/* Lists `dir` into `dest`: a sequence of entries, each a little-endian `u32` byte count
   followed by that many WTF-8 name bytes (and, with `kinds`, one kind byte: 1 file, 2 directory,
   3 other, 4 link), without `.` and `..`. Returns the bytes the listing needs; when `cap` is
   smaller than that, nothing is written and the caller grows its buffer. The listing with kinds
   uses the extended record, because only it carries the reparse tag. */
static int64_t tn_os_list_dir_impl(int64_t dir, uint64_t dest, uint64_t cap, int kinds) {
    tn_os_bytes out = {0, 0, 0};
    unsigned char* batch;
    FILE_INFO_BY_HANDLE_CLASS cls = kinds ? FileIdExtdDirectoryRestartInfo : FileIdBothDirectoryRestartInfo;
    int64_t rc;
    batch = (unsigned char*)malloc(65536);
    if (!batch) return tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY);
    tn_os_ok();
    for (;;) {
        BOOL ok = FALSE;
        DWORD e;
        size_t off = 0;
        int seen = 0;
        TN_GC_BLOCKING(ok = GetFileInformationByHandleEx((HANDLE)(intptr_t)dir, cls, batch, 65536));
        if (!ok) {
            e = GetLastError();
            if (e != ERROR_MORE_DATA && e != ERROR_NO_MORE_FILES) {
                BY_HANDLE_FILE_INFORMATION attrs;
                free(batch);
                free(out.data);
                /* A handle that is not a directory is `NotADirectory`, as on POSIX, whatever generic
                   code the directory query failed with. */
                if (GetFileInformationByHandle((HANDLE)(intptr_t)dir, &attrs) &&
                    !(attrs.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) {
                    return tn_os_err(TN_OSK_NOT_A_DIRECTORY, (int32_t)e);
                }
                return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
            }
            if (e == ERROR_NO_MORE_FILES) break;
        }
        for (;;) {
            size_t units;
            const WCHAR* name;
            DWORD attrs;
            ULONG tag = 0;
            ULONG next;
            int dot;
            int dotdot;
            if (kinds) {
                FILE_ID_EXTD_DIR_INFO* x = (FILE_ID_EXTD_DIR_INFO*)(batch + off);
                units = x->FileNameLength / 2;
                name = x->FileName;
                attrs = x->FileAttributes;
                tag = x->ReparsePointTag;
                next = x->NextEntryOffset;
            } else {
                FILE_ID_BOTH_DIR_INFO* b = (FILE_ID_BOTH_DIR_INFO*)(batch + off);
                units = b->FileNameLength / 2;
                name = b->FileName;
                attrs = b->FileAttributes;
                next = b->NextEntryOffset;
            }
            dot = units == 1 && name[0] == L'.';
            dotdot = units == 2 && name[0] == L'.' && name[1] == L'.';
            seen = 1;
            if (!dot && !dotdot) {
                size_t before = out.len;
                size_t put;
                if (!tn_os_bytes_reserve(&out, 4 + units * 3 + 4 + 1)) {
                    free(batch);
                    free(out.data);
                    return tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY);
                }
                out.len += 4;
                put = tn_os_wtf8_from_wide(name, units, out.data + out.len, out.cap - out.len);
                out.len += put;
                out.data[before] = (unsigned char)(put & 0xFF);
                out.data[before + 1] = (unsigned char)((put >> 8) & 0xFF);
                out.data[before + 2] = (unsigned char)((put >> 16) & 0xFF);
                out.data[before + 3] = (unsigned char)((put >> 24) & 0xFF);
                if (kinds) {
                    unsigned char kind = 1;
                    if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) {
                        kind = (tag == 0xA000000CUL || tag == 0xA0000003UL) ? 4 : 3;
                    } else if (attrs & FILE_ATTRIBUTE_DIRECTORY) {
                        kind = 2;
                    }
                    out.data[out.len++] = kind;
                }
            }
            if (next == 0) break;
            off += next;
        }
        if (!ok && !seen) {
            /* More data with not one complete entry: the batch is smaller than a single name. */
            free(batch);
            free(out.data);
            return tn_os_err(TN_OSK_OTHER, ERROR_MORE_DATA);
        }
        cls = kinds ? FileIdExtdDirectoryInfo : FileIdBothDirectoryInfo;
    }
    free(batch);
    rc = (int64_t)out.len;
    if (out.len > 0 && out.len <= cap) {
        memcpy((void*)(uintptr_t)dest, out.data, out.len);
    }
    free(out.data);
    return rc;
}

int64_t tn_os_list_dir(int64_t dir, uint64_t dest, uint64_t cap) {
    return tn_os_list_dir_impl(dir, dest, cap, 0);
}

int64_t tn_os_list_dir_kinds(int64_t dir, uint64_t dest, uint64_t cap) {
    return tn_os_list_dir_impl(dir, dest, cap, 1);
}

/* Section 2.31 item 2: `flags` bit 0 is the read-only fact, bit 1 says `mode` is meant. Windows has no
   permission mode, so a meant mode is `Unsupported`; the read-only attribute is applied to the handle. */
static int64_t tn_os_apply_permissions(HANDLE h, uint64_t mode, uint64_t flags) {
    BY_HANDLE_FILE_INFORMATION info;
    FILE_BASIC_INFO bi;
    (void)mode;
    if (flags & 2) return tn_os_err(TN_OSK_UNSUPPORTED, 0);
    if (!GetFileInformationByHandle(h, &info)) {
        DWORD e = GetLastError();
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    memset(&bi, 0, sizeof(bi));
    bi.FileAttributes = (flags & 1) ? (info.dwFileAttributes | FILE_ATTRIBUTE_READONLY)
                                    : (info.dwFileAttributes & ~(DWORD)FILE_ATTRIBUTE_READONLY);
    if (bi.FileAttributes == 0) bi.FileAttributes = FILE_ATTRIBUTE_NORMAL;
    if (!SetFileInformationByHandle(h, FileBasicInfo, &bi, (DWORD)sizeof(bi))) {
        DWORD e = GetLastError();
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return 0;
}

int64_t tn_os_set_permissions_h(int64_t handle, uint64_t mode, uint64_t flags) {
    tn_os_ok();
    return tn_os_apply_permissions((HANDLE)(intptr_t)handle, mode, flags);
}

/* The named entry of `dir`, opened without following a link (a link is `EscapesRoot`) and changed on that
   handle, never by text. */
int64_t tn_os_set_permissions(int64_t dir, uint64_t name, uint64_t name_len, uint64_t mode, uint64_t flags) {
    int64_t h;
    int64_t r;
    tn_os_ok();
    h = tn_os_nt_open(dir, name, name_len, FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE, 1,
                      0x20UL | 0x00200000UL);
    if (h < 0) return h;
    r = tn_os_apply_permissions((HANDLE)(intptr_t)h, mode, flags);
    CloseHandle((HANDLE)(intptr_t)h);
    return r;
}

/* Section 2.44: the access (`mask` bit 0) and modification (bit 1) times of the named entry of `dir`, in
   nanoseconds since the Unix epoch, set on a handle opened without following a link. FILETIME counts
   100-nanosecond ticks, so the value is truncated to that resolution. */
int64_t tn_os_set_times(int64_t dir, uint64_t name, uint64_t name_len, int64_t accessed_ns,
                        int64_t modified_ns, uint64_t mask) {
    int64_t h;
    FILETIME a, m;
    uint64_t ta, tm;
    BOOL ok;
    tn_os_ok();
    h = tn_os_nt_open(dir, name, name_len, FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE, 1,
                      0x20UL | 0x00200000UL);
    if (h < 0) return h;
    ta = (uint64_t)(accessed_ns / 100 + 116444736000000000LL);
    tm = (uint64_t)(modified_ns / 100 + 116444736000000000LL);
    a.dwLowDateTime = (DWORD)ta;
    a.dwHighDateTime = (DWORD)(ta >> 32);
    m.dwLowDateTime = (DWORD)tm;
    m.dwHighDateTime = (DWORD)(tm >> 32);
    ok = SetFileTime((HANDLE)(intptr_t)h, NULL, (mask & 1) ? &a : NULL, (mask & 2) ? &m : NULL);
    if (!ok) {
        DWORD e = GetLastError();
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    CloseHandle((HANDLE)(intptr_t)h);
    return 0;
}

#ifndef FSCTL_SET_REPARSE_POINT
#define FSCTL_SET_REPARSE_POINT 0x000900A4UL
#endif
#ifndef FSCTL_GET_REPARSE_POINT
#define FSCTL_GET_REPARSE_POINT 0x000900A8UL
#endif

/* The reparse record of a symbolic link, with the fixed header and the name buffer. */
typedef struct {
    ULONG ReparseTag;
    USHORT ReparseDataLength;
    USHORT Reserved;
    USHORT SubstituteNameOffset;
    USHORT SubstituteNameLength;
    USHORT PrintNameOffset;
    USHORT PrintNameLength;
    ULONG Flags;
    WCHAR PathBuffer[1];
} tn_os_symlink_record;

/* Creates `name` under `dir` as a symbolic link to the stored text `target` (`flavor` 0 file, 1 directory).
   The object is created without following anything and the reparse data is set on its handle; if the
   privilege is missing (error 1314, `PermissionDenied`) the object created for it is removed again. */
int64_t tn_os_symlink(int64_t dir, uint64_t name, uint64_t name_len, uint64_t target, uint64_t target_len,
                      uint64_t flavor) {
    int64_t h;
    wchar_t* w;
    size_t wn = 0;
    size_t i;
    size_t bytes;
    unsigned char* buf;
    tn_os_symlink_record* rec;
    DWORD got = 0;
    BOOL ok;
    tn_os_ok();
    if (!tn_os_link_target_ok((const unsigned char*)(uintptr_t)target, (size_t)target_len)) {
        return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
    }
    w = tn_os_wide_from_wtf8((const unsigned char*)(uintptr_t)target, (size_t)target_len, &wn);
    if (!w) return tn_os_err(TN_OSK_INVALID_PATH, 0);
    for (i = 0; i < wn; i++) if (w[i] == L'/') w[i] = L'\\';
    bytes = offsetof(tn_os_symlink_record, PathBuffer) + wn * 2 * 2;
    buf = (unsigned char*)calloc(1, bytes);
    if (!buf) {
        free(w);
        return tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY);
    }
    rec = (tn_os_symlink_record*)buf;
    rec->ReparseTag = 0xA000000CUL;
    rec->ReparseDataLength = (USHORT)(bytes - 8);
    rec->SubstituteNameOffset = 0;
    rec->SubstituteNameLength = (USHORT)(wn * 2);
    rec->PrintNameOffset = (USHORT)(wn * 2);
    rec->PrintNameLength = (USHORT)(wn * 2);
    rec->Flags = 1; /* SYMLINK_FLAG_RELATIVE */
    memcpy(rec->PathBuffer, w, wn * 2);
    memcpy((unsigned char*)rec->PathBuffer + wn * 2, w, wn * 2);
    free(w);
    h = tn_os_nt_open_link(dir, name, name_len,
                           DELETE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | FILE_WRITE_DATA | FILE_WRITE_EA | SYNCHRONIZE,
                           2 /* FILE_CREATE */, 0x20UL | 0x00200000UL | (flavor ? 0x1UL : 0x40UL), 1);
    if (h < 0) {
        free(buf);
        return h;
    }
    TN_GC_BLOCKING(ok = DeviceIoControl((HANDLE)(intptr_t)h, FSCTL_SET_REPARSE_POINT, buf, (DWORD)bytes, 0, 0, &got, 0));
    free(buf);
    if (!ok) {
        DWORD e = GetLastError();
        FILE_DISPOSITION_INFO_EX info;
        memset(&info, 0, sizeof(info));
        info.Flags = FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS;
        SetFileInformationByHandle((HANDLE)(intptr_t)h, FileDispositionInfoEx, &info, (DWORD)sizeof(info));
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    CloseHandle((HANDLE)(intptr_t)h);
    return 0;
}

/* The stored target of the link `name` under `dir`, as WTF-8 with `/` for every separator; a mount
   point loses its `\\??\\` prefix. Returns the bytes needed, writing them only when `cap` is large enough.
   A name that is not a link is `InvalidPath`. */
int64_t tn_os_read_link(int64_t dir, uint64_t name, uint64_t name_len, uint64_t dest, uint64_t cap) {
    int64_t h;
    unsigned char* buf;
    DWORD got = 0;
    BOOL ok;
    ULONG tag;
    size_t sub_off;
    size_t sub_len;
    size_t print_off;
    size_t print_len;
    const unsigned char* names;
    const WCHAR* text;
    size_t units;
    unsigned char* out;
    size_t need;
    size_t k;
    tn_os_ok();
    h = tn_os_nt_open_link(dir, name, name_len, FILE_READ_ATTRIBUTES | SYNCHRONIZE, 1, 0x20UL | 0x00200000UL, 1);
    if (h < 0) return h;
    buf = (unsigned char*)malloc(16384);
    if (!buf) {
        CloseHandle((HANDLE)(intptr_t)h);
        return tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY);
    }
    TN_GC_BLOCKING(ok = DeviceIoControl((HANDLE)(intptr_t)h, FSCTL_GET_REPARSE_POINT, 0, 0, buf, 16384, &got, 0));
    CloseHandle((HANDLE)(intptr_t)h);
    if (!ok) {
        DWORD e = GetLastError();
        free(buf);
        /* A name that carries no reparse data is not a link. */
        if (e == 4390) return tn_os_err(TN_OSK_INVALID_PATH, (int32_t)e); /* ERROR_NOT_A_REPARSE_POINT */
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    tag = *(ULONG*)buf;
    if (tag != 0xA000000CUL && tag != 0xA0000003UL) {
        free(buf);
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    sub_off = *(USHORT*)(buf + 8);
    sub_len = *(USHORT*)(buf + 10);
    print_off = *(USHORT*)(buf + 12);
    print_len = *(USHORT*)(buf + 14);
    names = buf + (tag == 0xA000000CUL ? 20 : 16);
    if (tag == 0xA000000CUL && print_len > 0) {
        text = (const WCHAR*)(names + print_off);
        units = print_len / 2;
    } else {
        text = (const WCHAR*)(names + sub_off);
        units = sub_len / 2;
        if (units >= 4 && text[0] == L'\\' && text[1] == L'?' && text[2] == L'?' && text[3] == L'\\') {
            text += 4;
            units -= 4;
        }
    }
    out = (unsigned char*)malloc(units * 3 + 4);
    if (!out) {
        free(buf);
        return tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY);
    }
    need = tn_os_wtf8_from_wide(text, units, out, units * 3 + 4);
    for (k = 0; k < need; k++) if (out[k] == '\\') out[k] = '/';
    if (need <= cap) memcpy((void*)(uintptr_t)dest, out, need);
    free(out);
    free(buf);
    return (int64_t)need;
}

/* Sets the length of a file opened for writing (truncates or extends with zeros). */
int64_t tn_os_set_len(int64_t handle, uint64_t len) {
    FILE_END_OF_FILE_INFO info;
    tn_os_ok();
    info.EndOfFile.QuadPart = (LONGLONG)len;
    if (!SetFileInformationByHandle((HANDLE)(intptr_t)handle, FileEndOfFileInfo, &info, (DWORD)sizeof(info))) {
        DWORD e = GetLastError();
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return 0;
}

int64_t tn_os_sync(int64_t handle) {
    BOOL ok = FALSE;
    tn_os_ok();
    TN_GC_BLOCKING(ok = FlushFileBuffers((HANDLE)(intptr_t)handle));
    if (!ok) {
        DWORD e = GetLastError();
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return 0;
}

/* Windows has no portable data-only flush below `FlushFileBuffers`, so the data form is the
   full one. */
int64_t tn_os_sync_data(int64_t handle) {
    return tn_os_sync(handle);
}

/* Section 2.45: a whole-file lock (`kind` 1 shared, 2 exclusive, 0 release). `wait` 0 returns 1 when
   another handle holds a conflicting lock instead of waiting. Windows byte-range locks are mandatory:
   while one handle holds a lock, reads and writes of the file through other handles fail. */
int64_t tn_os_lock(int64_t handle, uint64_t kind, uint64_t wait) {
    OVERLAPPED ov;
    BOOL ok = FALSE;
    DWORD flags = 0;
    tn_os_ok();
    memset(&ov, 0, sizeof(ov));
    if (kind == 0) {
        if (!UnlockFileEx((HANDLE)(intptr_t)handle, 0, MAXDWORD, MAXDWORD, &ov)) {
            DWORD e = GetLastError();
            if (e == ERROR_NOT_LOCKED) return 0;
            return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
        }
        return 0;
    }
    if (kind == 2) flags |= LOCKFILE_EXCLUSIVE_LOCK;
    if (!wait) flags |= LOCKFILE_FAIL_IMMEDIATELY;
    TN_GC_BLOCKING(ok = LockFileEx((HANDLE)(intptr_t)handle, flags, 0, MAXDWORD, MAXDWORD, &ov));
    if (!ok) {
        DWORD e = GetLastError();
        if (!wait && (e == ERROR_LOCK_VIOLATION || e == ERROR_IO_PENDING)) return 1;
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return 0;
}
#elif defined(__unix__) || defined(__APPLE__)
#include <dirent.h>
#include <fcntl.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

static int tn_os_kind_errno(int e) {
    switch (e) {
    case ENOENT: return TN_OSK_NOT_FOUND;
    case EACCES: case EPERM: case EROFS: return TN_OSK_PERMISSION_DENIED;
    case EEXIST: return TN_OSK_ALREADY_EXISTS;
    case ENOTDIR: return TN_OSK_NOT_A_DIRECTORY;
    case EISDIR: return TN_OSK_IS_A_DIRECTORY;
    case ENOTEMPTY: return TN_OSK_DIRECTORY_NOT_EMPTY;
    case ENOSPC: return TN_OSK_NO_SPACE;
    case ELOOP: return TN_OSK_ESCAPES_ROOT;
    case EPIPE: return TN_OSK_BROKEN_PIPE;
    case ENAMETOOLONG: return TN_OSK_INVALID_PATH;
    default: return TN_OSK_OTHER;
    }
}

static int64_t tn_os_errno(void) {
    int e = errno;
    return tn_os_err(tn_os_kind_errno(e), (int32_t)e);
}

/* A NUL-terminated copy of `n` bytes (`openat` takes a C string); freed by the caller. */
static char* tn_os_cstring(uint64_t addr, size_t n) {
    char* s = (char*)malloc(n + 1);
    if (!s) return 0;
    memcpy(s, (const void*)(uintptr_t)addr, n);
    s[n] = 0;
    return s;
}

int64_t tn_os_open_host_dir(uint64_t path, uint64_t len) {
    char* s;
    int fd = -1;
    tn_os_ok();
    if (len == 0 || len > 32768) return tn_os_err(TN_OSK_INVALID_PATH, 0);
    s = tn_os_cstring(path, (size_t)len);
    if (!s) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    if (strlen(s) != (size_t)len) { free(s); return tn_os_err(TN_OSK_INVALID_PATH, 0); }
    for (;;) {
        TN_GC_BLOCKING(fd = open(s, O_RDONLY | O_DIRECTORY | O_CLOEXEC));
        if (fd >= 0 || errno != EINTR) break;
    }
    free(s);
    if (fd < 0) return tn_os_errno();
    return (int64_t)fd;
}

/* `perm` is the permission set a created file starts with, before the umask (section 2.48); an
   existing file keeps its own. */
static int64_t tn_os_open_with(int64_t dir, uint64_t name, uint64_t name_len, uint64_t flags, unsigned perm) {
    char* s;
    int fl = O_CLOEXEC | O_NOFOLLOW;
    int fd = -1;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    if (!tn_os_flags_ok(flags)) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    if (flags & TN_OS_DIRECTORY) {
        fl |= O_RDONLY | O_DIRECTORY;
    } else {
        int rd = (flags & TN_OS_READ) != 0;
        int wr = (flags & (TN_OS_WRITE | TN_OS_APPEND)) != 0;
        fl |= rd && wr ? O_RDWR : wr ? O_WRONLY : O_RDONLY;
        if (flags & TN_OS_APPEND) fl |= O_APPEND;
        if (flags & TN_OS_CREATE_NEW) fl |= O_CREAT | O_EXCL;
        else if (flags & TN_OS_CREATE) fl |= O_CREAT;
        if (flags & TN_OS_TRUNCATE) fl |= O_TRUNC;
    }
    s = tn_os_cstring(name, (size_t)name_len);
    if (!s) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    for (;;) {
        TN_GC_BLOCKING(fd = openat((int)dir, s, fl, perm));
        if (fd >= 0 || errno != EINTR) break;
    }
    if (fd < 0) {
        /* `O_NOFOLLOW` on a symlink fails with `ELOOP`, but together with `O_DIRECTORY` Linux reports
           `ENOTDIR`. A link is `EscapesRoot` whichever way the kernel says no (Phase 51 section 2.14). */
        int e = errno;
        if (e == ENOTDIR || e == ELOOP) {
            struct stat ls;
            if (fstatat((int)dir, s, &ls, AT_SYMLINK_NOFOLLOW) == 0 && S_ISLNK(ls.st_mode)) {
                free(s);
                return tn_os_err(TN_OSK_ESCAPES_ROOT, (int32_t)e);
            }
        }
        free(s);
        errno = e;
        return tn_os_errno();
    }
    free(s);
    /* A directory opened as a file is `IsADirectory`, the arm Windows already returns: POSIX
       would hand back a descriptor for the directory. */
    if (!(flags & TN_OS_DIRECTORY)) {
        struct stat st;
        if (fstat(fd, &st) != 0) {
            int64_t e = tn_os_errno();
            close(fd);
            return e;
        }
        if (S_ISDIR(st.st_mode)) {
            close(fd);
            return tn_os_err(TN_OSK_IS_A_DIRECTORY, 0);
        }
    }
    return (int64_t)fd;
}

int64_t tn_os_open(int64_t dir, uint64_t name, uint64_t name_len, uint64_t flags) {
    return tn_os_open_with(dir, name, name_len, flags, 0666);
}

/* The library checks the range; this guard keeps the bits outside the permission set out of `openat`. */
int64_t tn_os_open_mode(int64_t dir, uint64_t name, uint64_t name_len, uint64_t flags, uint64_t perm) {
    if (perm > 07777) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    return tn_os_open_with(dir, name, name_len, flags, (unsigned)perm);
}

int64_t tn_os_read_at(int64_t handle, uint64_t offset, uint64_t dest, uint64_t cap) {
    ssize_t r = -1;
    tn_os_ok();
    if (cap == 0) return 0;
    for (;;) {
        TN_GC_BLOCKING(r = pread((int)handle, (void*)(uintptr_t)dest, (size_t)cap, (long long)offset));
        if (r >= 0 || errno != EINTR) break;
    }
    if (r < 0) return tn_os_errno();
    return (int64_t)r;
}

int64_t tn_os_write_at(int64_t handle, uint64_t offset, uint64_t src, uint64_t len) {
    ssize_t r = -1;
    tn_os_ok();
    TN_FAULT_WRITE();
    if (len == 0) return 0;
    for (;;) {
        if (offset == UINT64_MAX) {
            TN_GC_BLOCKING(r = write((int)handle, (const void*)(uintptr_t)src, (size_t)len));
        } else {
            TN_GC_BLOCKING(r = pwrite((int)handle, (const void*)(uintptr_t)src, (size_t)len, (long long)offset));
        }
        if (r >= 0 || errno != EINTR) break;
    }
    if (r < 0) return tn_os_errno();
    return (int64_t)r;
}

/* The descriptor is released whatever `close` reports (POSIX leaves it unspecified after an
   error; Linux always releases it), so it is never closed again (section 2.39 item 3). */
int64_t tn_os_close(int64_t handle) {
    tn_os_ok();
    TN_FAULT_CLOSE_ENTER();
    if (close((int)handle) != 0) return tn_os_errno();
    return TN_FAULT_CLOSE_RESULT(0);
}

/* Phase 51 section 2.33 item 6: a new open file description of the same directory (its own
   enumeration offset), close-on-exec set by the same call, so nothing is inherited. */
int64_t tn_os_reopen(int64_t handle) {
    int fd = -1;
    tn_os_ok();
    for (;;) {
        TN_GC_BLOCKING(fd = openat((int)handle, ".", O_RDONLY | O_DIRECTORY | O_CLOEXEC));
        if (fd >= 0 || errno != EINTR) break;
    }
    if (fd < 0) return tn_os_errno();
    return (int64_t)fd;
}

/* The four words `tn_os_stat` and `tn_os_stat_at` fill: size in bytes, kind (1 file,
   2 directory, 3 other), the modification time in nanoseconds since the Unix epoch (signed,
   written as its two's-complement word), and flags (bit 0 read-only). */
static void tn_os_stat_words_w(const struct stat* s, uint64_t out, int wide) {
    uint64_t* o = (uint64_t*)(uintptr_t)out;
    o[0] = (uint64_t)s->st_size;
    o[1] = S_ISREG(s->st_mode) ? 1 : S_ISDIR(s->st_mode) ? 2 : (wide && S_ISLNK(s->st_mode)) ? 4 : 3;
#if defined(__APPLE__)
    o[2] = (uint64_t)((int64_t)s->st_mtimespec.tv_sec * 1000000000LL + (int64_t)s->st_mtimespec.tv_nsec);
#else
    o[2] = (uint64_t)((int64_t)s->st_mtim.tv_sec * 1000000000LL + (int64_t)s->st_mtim.tv_nsec);
#endif
    o[3] = (s->st_mode & 0222) == 0 ? 1 : 0;
    if (wide) {
        o[3] |= 2; /* the mode word is real */
        o[4] = (uint64_t)(s->st_mode & 07777);
#if defined(__APPLE__)
        o[5] = (uint64_t)((int64_t)s->st_atimespec.tv_sec * 1000000000LL + (int64_t)s->st_atimespec.tv_nsec);
#else
        o[5] = (uint64_t)((int64_t)s->st_atim.tv_sec * 1000000000LL + (int64_t)s->st_atim.tv_nsec); /* access */
#endif
    }
}

static void tn_os_stat_words(const struct stat* s, uint64_t out) {
    tn_os_stat_words_w(s, out, 0);
}

int64_t tn_os_stat(int64_t handle, uint64_t out) {
    struct stat s;
    tn_os_ok();
    if (fstat((int)handle, &s) != 0) return tn_os_errno();
    tn_os_stat_words(&s, out);
    return 0;
}

int64_t tn_os_stat_x(int64_t handle, uint64_t out) {
    struct stat s;
    tn_os_ok();
    if (fstat((int)handle, &s) != 0) return tn_os_errno();
    tn_os_stat_words_w(&s, out, 1);
    return 0;
}

int64_t tn_os_set_len(int64_t handle, uint64_t len) {
    tn_os_ok();
    if (ftruncate((int)handle, (long long)len) != 0) return tn_os_errno();
    return 0;
}

int64_t tn_os_sync(int64_t handle) {
    int r = -1;
    tn_os_ok();
    TN_GC_BLOCKING(r = fsync((int)handle));
    if (r != 0) return tn_os_errno();
    return 0;
}

/* Section 2.45: `flock`, the lock of the open file description, released on close. */
int64_t tn_os_lock(int64_t handle, uint64_t kind, uint64_t wait) {
    int op = kind == 0 ? LOCK_UN : kind == 1 ? LOCK_SH : LOCK_EX;
    int r = -1;
    tn_os_ok();
    if (kind != 0 && !wait) op |= LOCK_NB;
    TN_GC_BLOCKING(r = flock((int)handle, op));
    if (r != 0) {
        if (!wait && errno == EWOULDBLOCK) return 1;
        return tn_os_errno();
    }
    return 0;
}

int64_t tn_os_sync_data(int64_t handle) {
    int r = -1;
    tn_os_ok();
#if defined(__APPLE__)
    TN_GC_BLOCKING(r = fsync((int)handle));
#else
    TN_GC_BLOCKING(r = fdatasync((int)handle));
#endif
    if (r != 0) return tn_os_errno();
    return 0;
}

/* A link is never followed: one met as the final component of a removal or a rename is
   `EscapesRoot`. POSIX would unlink the link itself rather than follow it, so the refusal is
   the provider's policy, kept uniform with opening and with the Windows branch. */
static int64_t tn_os_link_refused(int dir, const char* name) {
    struct stat s;
    if (fstatat(dir, name, &s, AT_SYMLINK_NOFOLLOW) != 0) return tn_os_errno();
    if (S_ISLNK(s.st_mode)) return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
    return 0;
}

int64_t tn_os_create_dir(int64_t dir, uint64_t name, uint64_t name_len) {
    char* s;
    int r = -1;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    s = tn_os_cstring(name, (size_t)name_len);
    if (!s) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    TN_GC_BLOCKING(r = mkdirat((int)dir, s, 0777));
    free(s);
    if (r != 0) return tn_os_errno();
    return 0;
}

int64_t tn_os_remove_file(int64_t dir, uint64_t name, uint64_t name_len) {
    char* s;
    int64_t check;
    int r = -1;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    s = tn_os_cstring(name, (size_t)name_len);
    if (!s) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    (void)check;
    /* Section 2.31 item 5: `unlinkat` removes a link itself and never follows it. */
    TN_GC_BLOCKING(r = unlinkat((int)dir, s, 0));
    free(s);
    if (r != 0) return tn_os_errno();
    return 0;
}

int64_t tn_os_remove_dir(int64_t dir, uint64_t name, uint64_t name_len) {
    char* s;
    int64_t check;
    int r = -1;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    s = tn_os_cstring(name, (size_t)name_len);
    if (!s) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    check = tn_os_link_refused((int)dir, s);
    if (check < 0) {
        free(s);
        return check;
    }
    TN_GC_BLOCKING(r = unlinkat((int)dir, s, AT_REMOVEDIR));
    free(s);
    if (r != 0) return tn_os_errno();
    return 0;
}

static int64_t tn_os_rename_with(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                                 int64_t to_dir, uint64_t to_name, uint64_t to_len, int replace) {
    char* a;
    char* b;
    struct stat s;
    int64_t check;
    int r = -1;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)from_name, (size_t)from_len) ||
        !tn_os_component_ok((const unsigned char*)(uintptr_t)to_name, (size_t)to_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    a = tn_os_cstring(from_name, (size_t)from_len);
    b = tn_os_cstring(to_name, (size_t)to_len);
    if (!a || !b) {
        free(a);
        free(b);
        return tn_os_err(TN_OSK_OTHER, ENOMEM);
    }
    check = tn_os_link_refused((int)from_dir, a);
    if (check < 0) {
        free(a);
        free(b);
        return check;
    }
    /* No replacement: an existing destination is refused, as on Windows. */
    if (!replace && fstatat((int)to_dir, b, &s, AT_SYMLINK_NOFOLLOW) == 0) {
        free(a);
        free(b);
        return tn_os_err(TN_OSK_ALREADY_EXISTS, 0);
    }
    if (!replace && errno != ENOENT) {
        check = tn_os_errno();
        free(a);
        free(b);
        return check;
    }
    TN_GC_BLOCKING(r = renameat((int)from_dir, a, (int)to_dir, b));
    free(a);
    free(b);
    if (r != 0) return tn_os_errno();
    return 0;
}

/* Section 2.46: `linkat` with no flags names the source itself, never the target of a link; a link source
   is refused first, as everywhere else. An existing destination is `EEXIST`. */
int64_t tn_os_hard_link(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                        int64_t to_dir, uint64_t to_name, uint64_t to_len) {
    char* a;
    char* b;
    int64_t check;
    int r = -1;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)from_name, (size_t)from_len) ||
        !tn_os_component_ok((const unsigned char*)(uintptr_t)to_name, (size_t)to_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    a = tn_os_cstring(from_name, (size_t)from_len);
    b = tn_os_cstring(to_name, (size_t)to_len);
    if (!a || !b) {
        free(a);
        free(b);
        return tn_os_err(TN_OSK_OTHER, ENOMEM);
    }
    check = tn_os_link_refused((int)from_dir, a);
    if (check < 0) {
        free(a);
        free(b);
        return check;
    }
    TN_GC_BLOCKING(r = linkat((int)from_dir, a, (int)to_dir, b, 0));
    free(a);
    free(b);
    if (r != 0) return tn_os_errno();
    return 0;
}

int64_t tn_os_rename(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                     int64_t to_dir, uint64_t to_name, uint64_t to_len) {
    return tn_os_rename_with(from_dir, from_name, from_len, to_dir, to_name, to_len, 0);
}

/* `renameat` replaces an existing destination atomically. */
int64_t tn_os_rename_replace(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                             int64_t to_dir, uint64_t to_name, uint64_t to_len) {
    return tn_os_rename_with(from_dir, from_name, from_len, to_dir, to_name, to_len, 1);
}

/* Makes a create, removal or rename inside the directory durable. */
int64_t tn_os_sync_dir(int64_t handle) {
    int r = -1;
    tn_os_ok();
    TN_GC_BLOCKING(r = fsync((int)handle));
    if (r != 0) return tn_os_errno();
    return 0;
}

int64_t tn_os_stat_at(int64_t dir, uint64_t name, uint64_t name_len, uint64_t out) {
    char* s;
    struct stat st;
    int64_t r;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    s = tn_os_cstring(name, (size_t)name_len);
    if (!s) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    r = fstatat((int)dir, s, &st, AT_SYMLINK_NOFOLLOW);
    free(s);
    if (r != 0) return tn_os_errno();
    if (S_ISLNK(st.st_mode)) return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
    tn_os_stat_words(&st, out);
    return 0;
}

int64_t tn_os_stat_at_x(int64_t dir, uint64_t name, uint64_t name_len, uint64_t out, uint64_t follow) {
    char* s;
    struct stat st;
    int64_t r;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    s = tn_os_cstring(name, (size_t)name_len);
    if (!s) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    r = fstatat((int)dir, s, &st, AT_SYMLINK_NOFOLLOW);
    free(s);
    if (r != 0) return tn_os_errno();
    if (follow && S_ISLNK(st.st_mode)) return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
    tn_os_stat_words_w(&st, out, 1);
    return 0;
}

static int64_t tn_os_list_dir_impl(int64_t dir, uint64_t dest, uint64_t cap, int kinds) {
    tn_os_bytes out = {0, 0, 0};
    DIR* d;
    struct dirent* entry;
    int fd = -1;
    int64_t rc;
    tn_os_ok();
    TN_GC_BLOCKING(fd = dup((int)dir));
    if (fd < 0) return tn_os_errno();
    TN_GC_BLOCKING(d = fdopendir(fd));
    if (!d) {
        int64_t e = tn_os_errno();
        close(fd);
        return e;
    }
    /* `dup` shares the open file description, and with it the directory offset: without a rewind a
       second listing of the same handle starts where the first one ended and finds nothing. */
    rewinddir(d);
    errno = 0;
    while ((entry = readdir(d)) != 0) {
        const char* name = entry->d_name;
        size_t n;
        size_t before;
        if (name[0] == '.' && (name[1] == 0 || (name[1] == '.' && name[2] == 0))) continue;
        n = strlen(name);
        before = out.len;
        if (!tn_os_bytes_reserve(&out, 4 + n + 1)) {
            closedir(d);
            free(out.data);
            return tn_os_err(TN_OSK_OTHER, ENOMEM);
        }
        out.len += 4;
        memcpy(out.data + out.len, name, n);
        out.len += n;
        out.data[before] = (unsigned char)(n & 0xFF);
        out.data[before + 1] = (unsigned char)((n >> 8) & 0xFF);
        out.data[before + 2] = (unsigned char)((n >> 16) & 0xFF);
        out.data[before + 3] = (unsigned char)((n >> 24) & 0xFF);
        if (kinds) {
            unsigned char kind = 3;
            if (entry->d_type == DT_REG) kind = 1;
            else if (entry->d_type == DT_DIR) kind = 2;
            else if (entry->d_type == DT_LNK) kind = 4;
            else if (entry->d_type == DT_UNKNOWN) {
                struct stat st;
                if (fstatat(fd, name, &st, AT_SYMLINK_NOFOLLOW) == 0) {
                    kind = S_ISREG(st.st_mode) ? 1 : S_ISDIR(st.st_mode) ? 2 : S_ISLNK(st.st_mode) ? 4 : 3;
                }
            }
            out.data[out.len++] = kind;
        }
        errno = 0;
    }
    if (errno != 0) {
        rc = tn_os_errno();
        closedir(d);
        free(out.data);
        return rc;
    }
    closedir(d);
    rc = (int64_t)out.len;
    if (out.len > 0 && out.len <= cap) {
        memcpy((void*)(uintptr_t)dest, out.data, out.len);
    }
    free(out.data);
    return rc;
}

int64_t tn_os_list_dir(int64_t dir, uint64_t dest, uint64_t cap) {
    return tn_os_list_dir_impl(dir, dest, cap, 0);
}

int64_t tn_os_list_dir_kinds(int64_t dir, uint64_t dest, uint64_t cap) {
    return tn_os_list_dir_impl(dir, dest, cap, 1);
}

/* Section 2.31 item 2 and 3. `flags` bit 0 is the read-only fact, bit 1 says `mode` is meant. */
static mode_t tn_os_wanted_mode(mode_t current, uint64_t mode, uint64_t flags) {
    if (flags & 2) return (mode_t)(mode & 07777);
    if (flags & 1) return (mode_t)(current & 07777 & ~0222);
    return (mode_t)((current & 07777) | 0200); /* restore the owner write bit only */
}

int64_t tn_os_set_permissions_h(int64_t handle, uint64_t mode, uint64_t flags) {
    struct stat st;
    tn_os_ok();
    if (fstat((int)handle, &st) != 0) return tn_os_errno();
    if (fchmod((int)handle, tn_os_wanted_mode(st.st_mode, mode, flags)) != 0) return tn_os_errno();
    return 0;
}

static struct timespec tn_os_timespec(int64_t ns) {
    struct timespec t;
    int64_t sec = ns / 1000000000LL;
    int64_t rem = ns % 1000000000LL;
    if (rem < 0) {
        rem += 1000000000LL;
        sec -= 1;
    }
    t.tv_sec = sec;
    t.tv_nsec = (long)rem;
    return t;
}

/* Section 2.44: the times of the named entry of `dir`. A link is `EscapesRoot`; the change itself uses
   `AT_SYMLINK_NOFOLLOW`, so a link put in its place after the check gets its own times changed and
   nothing outside the root is touched. */
int64_t tn_os_set_times(int64_t dir, uint64_t name, uint64_t name_len, int64_t accessed_ns,
                        int64_t modified_ns, uint64_t mask) {
    char* s;
    struct stat st;
    struct timespec ts[2];
    int r;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    s = tn_os_cstring(name, (size_t)name_len);
    if (!s) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    if (fstatat((int)dir, s, &st, AT_SYMLINK_NOFOLLOW) != 0) {
        int64_t e = tn_os_errno();
        free(s);
        return e;
    }
    if (S_ISLNK(st.st_mode)) {
        free(s);
        return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
    }
    ts[0] = tn_os_timespec(accessed_ns);
    ts[1] = tn_os_timespec(modified_ns);
    if (!(mask & 1)) ts[0].tv_nsec = UTIME_OMIT;
    if (!(mask & 2)) ts[1].tv_nsec = UTIME_OMIT;
    r = utimensat((int)dir, s, ts, AT_SYMLINK_NOFOLLOW);
    free(s);
    if (r != 0) return tn_os_errno();
    return 0;
}

#if defined(__linux__)
#include <sys/syscall.h>
#ifndef SYS_fchmodat2
#define SYS_fchmodat2 452
#endif
#ifndef O_PATH
#define O_PATH 010000000 /* the Linux value, for a header without _GNU_SOURCE */
#endif
#endif

/* The entry is changed through a handle that names its inode: `fchmodat2(AT_SYMLINK_NOFOLLOW)` when the
   kernel has it, else `chmod` on `/proc/self/fd/N` of an `O_PATH|O_NOFOLLOW` descriptor. Both fail
   closed with `EOPNOTSUPP` on a symbolic link, which is reported as `EscapesRoot`. A path built from the
   caller's text is never used. */
int64_t tn_os_set_permissions(int64_t dir, uint64_t name, uint64_t name_len, uint64_t mode, uint64_t flags) {
    char* s;
    struct stat st;
    mode_t want;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    s = tn_os_cstring(name, (size_t)name_len);
    if (!s) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    if (fstatat((int)dir, s, &st, AT_SYMLINK_NOFOLLOW) != 0) {
        int64_t e = tn_os_errno();
        free(s);
        return e;
    }
    if (S_ISLNK(st.st_mode)) {
        free(s);
        return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
    }
    want = tn_os_wanted_mode(st.st_mode, mode, flags);
#if defined(__linux__)
    {
        long r = syscall(SYS_fchmodat2, (int)dir, s, (unsigned int)want, AT_SYMLINK_NOFOLLOW);
        if (r == 0) {
            free(s);
            return 0;
        }
        if (errno == EOPNOTSUPP) {
            free(s);
            return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
        }
        if (errno != ENOSYS && errno != EINVAL) {
            int64_t e = tn_os_errno();
            free(s);
            return e;
        }
    }
    {
        char proc[64];
        int fd = openat((int)dir, s, O_PATH | O_NOFOLLOW | O_CLOEXEC);
        int r;
        int e;
        free(s);
        if (fd < 0) return tn_os_errno();
        snprintf(proc, sizeof(proc), "/proc/self/fd/%d", fd);
        r = chmod(proc, want);
        e = errno;
        close(fd);
        if (r == 0) return 0;
        if (e == EOPNOTSUPP) return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
        if (e == ENOENT) return tn_os_err(TN_OSK_UNSUPPORTED, 0); /* no /proc: neither mechanism exists */
        return tn_os_err(tn_os_kind_errno(e), (int32_t)e);
    }
#else
    {
        int r = fchmodat((int)dir, s, want, AT_SYMLINK_NOFOLLOW);
        free(s);
        if (r != 0) return tn_os_errno();
        return 0;
    }
#endif
}

/* Creates `name` under `dir` as a symbolic link whose stored text is `target` (`flavor` is ignored on
   POSIX). The text is checked first (relative, never above the link's directory). */
int64_t tn_os_symlink(int64_t dir, uint64_t name, uint64_t name_len, uint64_t target, uint64_t target_len,
                      uint64_t flavor) {
    char* s;
    char* t;
    int r;
    (void)flavor;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    if (!tn_os_link_target_ok((const unsigned char*)(uintptr_t)target, (size_t)target_len)) {
        return tn_os_err(TN_OSK_ESCAPES_ROOT, 0);
    }
    s = tn_os_cstring(name, (size_t)name_len);
    t = tn_os_cstring(target, (size_t)target_len);
    if (!s || !t) {
        free(s);
        free(t);
        return tn_os_err(TN_OSK_OTHER, ENOMEM);
    }
    r = symlinkat(t, (int)dir, s);
    free(s);
    free(t);
    if (r != 0) return tn_os_errno();
    return 0;
}

/* The stored target of the link `name` under `dir`: the bytes needed are returned, written only when
   `cap` is large enough. A name that is not a link is `InvalidPath`. */
int64_t tn_os_read_link(int64_t dir, uint64_t name, uint64_t name_len, uint64_t dest, uint64_t cap) {
    char* s;
    char* buf;
    ssize_t n;
    tn_os_ok();
    if (!tn_os_component_ok((const unsigned char*)(uintptr_t)name, (size_t)name_len)) {
        return tn_os_err(TN_OSK_INVALID_PATH, 0);
    }
    s = tn_os_cstring(name, (size_t)name_len);
    buf = (char*)malloc(65536);
    if (!s || !buf) {
        free(s);
        free(buf);
        return tn_os_err(TN_OSK_OTHER, ENOMEM);
    }
    n = readlinkat((int)dir, s, buf, 65536);
    free(s);
    if (n < 0) {
        int e = errno;
        free(buf);
        if (e == EINVAL) return tn_os_err(TN_OSK_INVALID_PATH, e);
        return tn_os_err(tn_os_kind_errno(e), (int32_t)e);
    }
    if ((uint64_t)n <= cap) memcpy((void*)(uintptr_t)dest, buf, (size_t)n);
    free(buf);
    return (int64_t)n;
}
#else
int64_t tn_os_open_host_dir(uint64_t path, uint64_t len) { (void)path; (void)len; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_open(int64_t dir, uint64_t name, uint64_t name_len, uint64_t flags) {
    (void)dir; (void)name; (void)name_len; (void)flags;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_open_mode(int64_t dir, uint64_t name, uint64_t name_len, uint64_t flags, uint64_t perm) {
    (void)dir; (void)name; (void)name_len; (void)flags; (void)perm;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_read_at(int64_t handle, uint64_t offset, uint64_t dest, uint64_t cap) {
    (void)handle; (void)offset; (void)dest; (void)cap;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_write_at(int64_t handle, uint64_t offset, uint64_t src, uint64_t len) {
    (void)handle; (void)offset; (void)src; (void)len;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_close(int64_t handle) { (void)handle; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_reopen(int64_t handle) { (void)handle; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_stat(int64_t handle, uint64_t out) { (void)handle; (void)out; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_set_len(int64_t handle, uint64_t len) { (void)handle; (void)len; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_sync(int64_t handle) { (void)handle; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_sync_data(int64_t handle) { (void)handle; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_lock(int64_t handle, uint64_t kind, uint64_t wait) {
    (void)handle; (void)kind; (void)wait;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_create_dir(int64_t dir, uint64_t name, uint64_t name_len) {
    (void)dir; (void)name; (void)name_len;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_remove_file(int64_t dir, uint64_t name, uint64_t name_len) {
    (void)dir; (void)name; (void)name_len;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_remove_dir(int64_t dir, uint64_t name, uint64_t name_len) {
    (void)dir; (void)name; (void)name_len;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_rename(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                     int64_t to_dir, uint64_t to_name, uint64_t to_len) {
    (void)from_dir; (void)from_name; (void)from_len;
    (void)to_dir; (void)to_name; (void)to_len;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_rename_replace(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                             int64_t to_dir, uint64_t to_name, uint64_t to_len) {
    (void)from_dir; (void)from_name; (void)from_len;
    (void)to_dir; (void)to_name; (void)to_len;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_sync_dir(int64_t handle) { (void)handle; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_hard_link(int64_t from_dir, uint64_t from_name, uint64_t from_len,
                        int64_t to_dir, uint64_t to_name, uint64_t to_len) {
    (void)from_dir; (void)from_name; (void)from_len;
    (void)to_dir; (void)to_name; (void)to_len;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_stat_at(int64_t dir, uint64_t name, uint64_t name_len, uint64_t out) {
    (void)dir; (void)name; (void)name_len; (void)out;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_list_dir(int64_t dir, uint64_t dest, uint64_t cap) {
    (void)dir; (void)dest; (void)cap;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_stat_x(int64_t handle, uint64_t out) { (void)handle; (void)out; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_stat_at_x(int64_t dir, uint64_t name, uint64_t name_len, uint64_t out, uint64_t follow) {
    (void)dir; (void)name; (void)name_len; (void)out; (void)follow;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_list_dir_kinds(int64_t dir, uint64_t dest, uint64_t cap) {
    (void)dir; (void)dest; (void)cap;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_set_permissions_h(int64_t handle, uint64_t mode, uint64_t flags) {
    (void)handle; (void)mode; (void)flags;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_set_times(int64_t dir, uint64_t name, uint64_t name_len, int64_t accessed_ns,
                        int64_t modified_ns, uint64_t mask) {
    (void)dir; (void)name; (void)name_len; (void)accessed_ns; (void)modified_ns; (void)mask;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_set_permissions(int64_t dir, uint64_t name, uint64_t name_len, uint64_t mode, uint64_t flags) {
    (void)dir; (void)name; (void)name_len; (void)mode; (void)flags;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_symlink(int64_t dir, uint64_t name, uint64_t name_len, uint64_t target, uint64_t target_len,
                      uint64_t flavor) {
    (void)dir; (void)name; (void)name_len; (void)target; (void)target_len; (void)flavor;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_read_link(int64_t dir, uint64_t name, uint64_t name_len, uint64_t dest, uint64_t cap) {
    (void)dir; (void)name; (void)name_len; (void)dest; (void)cap;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
#endif

/* Appends `len` bytes at `src` at the end of the file (the library cannot spell the sentinel
   offset `UINT64_MAX` as a `usize` constant). */
int64_t tn_os_append(int64_t handle, uint64_t src, uint64_t len) {
    return tn_os_write_at(handle, UINT64_MAX, src, len);
}

/* The index plus one of the variable whose exact name (raw bytes on POSIX, WTF-8 on Windows) is
   `name`, or 0 (section 2.18). A name that is empty or contains `=` or NUL is never a variable;
   Windows compares names case-insensitively, other targets exactly. */
uint64_t tn_env_find_raw(uint64_t name_ptr, uint64_t name_len) {
    const unsigned char* name = (const unsigned char*)(uintptr_t)name_ptr;
    size_t n = (size_t)name_len;
    size_t i, k;
    tn_proc_ensure();
    if (n == 0 || !name) return 0;
    for (k = 0; k < n; k++) {
        if (name[k] == '=' || name[k] == 0) return 0;
    }
    for (i = 0; i < tn_proc_envc; i++) {
        const tn_os_text* have = &tn_proc_env_names_raw[i];
#if defined(_WIN32)
        size_t wa, wb;
        wchar_t* a = tn_os_wide_from_wtf8(name, n, &wa);
        wchar_t* b = tn_os_wide_from_wtf8((const unsigned char*)have->ptr, have->len, &wb);
        int equal = a && b && wa > 0 && wb > 0 && CompareStringOrdinal(a, (int)wa, b, (int)wb, TRUE) == CSTR_EQUAL;
        free(a);
        free(b);
        if (equal) return (uint64_t)i + 1;
#else
        if (have->len == n && memcmp(have->ptr, name, n) == 0) return (uint64_t)i + 1;
#endif
    }
    return 0;
}

/* --- Processes (Phase 51 section 2.17, OS-D15) -----------------------------------------
   A child is an opaque handle (a pointer to a C record the library frees by consuming it:
   `wait`, `kill` or `detach`). Spawn takes the program, the arguments and the environment
   overrides as packed buffers of [u32 little-endian byte count][bytes], a working directory and
   a flags word: two bits per stream (stdin at bit 0, stdout at bit 2, stderr at bit 4: 0 inherit,
   1 pipe, 2 discard, 3 close), bit 6 for "start from an empty environment" and bit 7 for a managed
   group (a Windows Job Object, a POSIX process group). An environment
   entry whose value count is 0xFFFFFFFF removes the variable. Every blocking call runs in
   a blocking region (OS-D4). `wait` answers the exit code (0 to 2^32-1) or, on POSIX for a
   signal, `(1 << 32) | signal`; a failure is `-(kind)`.
   Only the three standard streams reach the child. */
#define TN_OSP_INHERIT 0
#define TN_OSP_PIPE 1
#define TN_OSP_DISCARD 2
#define TN_OSP_CLOSE 3
#define TN_OSP_ENV_CLEAR 64
#define TN_OSP_GROUP 128

/* The next [u32 count][bytes] entry of a packed buffer; 0 at the end or when malformed. */
static int tn_os_pack_next(const unsigned char** at, const unsigned char* end,
                           const unsigned char** bytes, size_t* n) {
    size_t len;
    if (end - *at < 4) return 0;
    len = (size_t)(*at)[0] | ((size_t)(*at)[1] << 8) | ((size_t)(*at)[2] << 16) | ((size_t)(*at)[3] << 24);
    *at += 4;
    if ((size_t)(end - *at) < len) return 0;
    *bytes = *at;
    *n = len;
    *at += len;
    return 1;
}

/* The next environment entry: a name and a value, or a name alone (`*unset`) when the value count is
   0xFFFFFFFF. */
static int tn_os_env_next(const unsigned char** at, const unsigned char* end,
                          const unsigned char** name, size_t* nn,
                          const unsigned char** value, size_t* vn, int* unset) {
    if (!tn_os_pack_next(at, end, name, nn)) return 0;
    if (end - *at >= 4 && (*at)[0] == 0xFF && (*at)[1] == 0xFF && (*at)[2] == 0xFF && (*at)[3] == 0xFF) {
        *at += 4;
        *unset = 1;
        *value = *at;
        *vn = 0;
        return 1;
    }
    *unset = 0;
    return tn_os_pack_next(at, end, value, vn);
}

static int tn_os_has_nul(const unsigned char* s, size_t n) {
    size_t i;
    for (i = 0; i < n; i++) if (s[i] == 0) return 1;
    return 0;
}

/* An async spawn may fork between any two calls. On Linux both ends must
   already be close-on-exec when they first enter the descriptor table. */
#if defined(__linux__)
extern int pipe2(int [2], int);
static int tn_os_private_pipe(int fds[2]) { return pipe2(fds, O_CLOEXEC); }
#elif defined(__unix__) || defined(__APPLE__)
static int tn_os_private_pipe(int fds[2]) { return pipe(fds); }
#endif

/* The cancellation token (Phase 51 section 2.23): a shared flag that goes from clear to set once. A
   signaled token also owns an event (a Windows manual-reset event, a POSIX pipe) that `cancel` raises, so
   a blocked wait wakes at once; a polled one is read at the wait steps. `refs` counts the owners. */
typedef struct tn_cancel_token {
    int64_t observer;
    volatile int32_t refs;
    volatile int32_t flag;
#if defined(_WIN32)
    HANDLE event;
#else
    int fds[2];
#endif
} tn_cancel_token;

int64_t tn_cancel_new(int64_t wake) {
    tn_cancel_token* t = (tn_cancel_token*)calloc(1, sizeof(tn_cancel_token));
    if (!t) return 0;
    t->refs = 1;
#if defined(_WIN32)
    t->event = 0;
    if (wake) t->event = CreateEventW(0, TRUE, FALSE, 0);
#elif defined(__unix__) || defined(__APPLE__)
    t->fds[0] = -1;
    t->fds[1] = -1;
    if (wake) {
        int raw[2];
        if (tn_os_private_pipe(raw) == 0) {
            int a = fcntl(raw[0], F_DUPFD_CLOEXEC, 3);
            int b = fcntl(raw[1], F_DUPFD_CLOEXEC, 3);
            close(raw[0]);
            close(raw[1]);
            if (a >= 0 && b >= 0) {
                t->fds[0] = a;
                t->fds[1] = b;
            } else {
                if (a >= 0) close(a);
                if (b >= 0) close(b);
            }
        }
    }
#else
    (void)wake;
#endif
    return (int64_t)(intptr_t)t;
}

int64_t tn_cancel_clone(int64_t token) {
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    if (t) __atomic_add_fetch(&t->refs, 1, __ATOMIC_RELAXED);
    return token;
}

int64_t tn_cancel_release(int64_t token) {
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    if (!t) return 0;
    if (__atomic_sub_fetch(&t->refs, 1, __ATOMIC_ACQ_REL) == 0) {
        if (t->observer) tn_cancel_release(t->observer);
#if defined(_WIN32)
        if (t->event) CloseHandle(t->event);
#elif defined(__unix__) || defined(__APPLE__)
        if (t->fds[0] >= 0) close(t->fds[0]);
        if (t->fds[1] >= 0) close(t->fds[1]);
#endif
        free(t);
    }
    return 0;
}

static void tn_channel_notify(void *ch, int sending, int64_t token);

int64_t tn_cancel_signal(int64_t token) {
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    if (!t) return 0;
    if (__atomic_exchange_n(&t->flag, 1, __ATOMIC_SEQ_CST) == 0) {
        int64_t observer = __atomic_load_n(&t->observer, __ATOMIC_SEQ_CST);
        if (observer) tn_cancel_signal(observer);
        tn_channel_notify(NULL, -1, token);
#if defined(_WIN32)
        if (t->event) SetEvent(t->event);
#elif defined(__unix__) || defined(__APPLE__)
        if (t->fds[1] >= 0) {
            char one = 1;
            while (write(t->fds[1], &one, 1) < 0 && errno == EINTR) {}
        }
#endif
    }
    return 0;
}

int64_t tn_cancel_is_set(int64_t token) {
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    return t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE) != 0;
}

/* The weak stand-ins of the net fragment (Phase 51 section 2.24). `ProcessContext.net` makes every program that
   imports `std.context` carry the bodies of `std.net`, which call these symbols; a program that does not use the
   network links no fragment, and these report `Unsupported` (code 15) if they are ever reached. The real fragment
   (`NET_RUNTIME`) defines the same names strongly and replaces them. */
#define TN_NET_WEAK __attribute__((weak))
TN_NET_WEAK int64_t tn_net_listen(const uint8_t* a, int64_t f, int64_t p, int64_t s, int64_t b) { (void)a; (void)f; (void)p; (void)s; (void)b; return -15; }
TN_NET_WEAK int64_t tn_net_connect(const uint8_t* a, int64_t f, int64_t p, int64_t s, int64_t t, int64_t k) { (void)a; (void)f; (void)p; (void)s; (void)t; (void)k; return -15; }
TN_NET_WEAK int64_t tn_net_happy_connect(const uint8_t* a, int64_t c, int64_t d, int64_t t) { (void)a;(void)c;(void)d;(void)t; return -15; }
TN_NET_WEAK int64_t tn_net_unix_open(const uint8_t* a,int64_t n,int64_t b,int64_t d,int64_t t) { (void)a;(void)n;(void)b;(void)d;(void)t; return -15; }
TN_NET_WEAK int64_t tn_net_unix_accept(int64_t h,int64_t d,int64_t t) { (void)h;(void)d;(void)t; return -15; }
TN_NET_WEAK int64_t tn_net_pass_socket(int64_t h,int64_t s,int64_t c,int64_t d,int64_t t,int64_t* kind) { (void)h;(void)s;(void)c;(void)d;(void)t;(void)kind; return -15; }
TN_NET_WEAK int64_t tn_net_connect_fast_open(const uint8_t* a, int64_t f, int64_t p, int64_t s, const uint8_t* d, int64_t n, int64_t ms, int64_t t, int64_t* accepted) { (void)a;(void)f;(void)p;(void)s;(void)d;(void)n;(void)ms;(void)t;(void)accepted; return -15; }
TN_NET_WEAK int64_t tn_net_accept(int64_t l, int64_t t, int64_t k) { (void)l; (void)t; (void)k; return -15; }
TN_NET_WEAK int64_t tn_net_read(int64_t h, uint8_t* b, int64_t c, int64_t t, int64_t k) { (void)h; (void)b; (void)c; (void)t; (void)k; return -15; }
TN_NET_WEAK int64_t tn_net_write(int64_t h, const uint8_t* b, int64_t c, int64_t t, int64_t k) { (void)h; (void)b; (void)c; (void)t; (void)k; return -15; }
TN_NET_WEAK int64_t tn_net_shutdown_write(int64_t h) { (void)h; return -15; }
/* A missing transport cannot certify that the input is idle for reuse. */
TN_NET_WEAK int64_t tn_net_input_idle(int64_t h) { (void)h; return 0; }
TN_NET_WEAK int64_t tn_net_addr(int64_t h, int64_t w, uint8_t* o) { (void)h; (void)w; (void)o; return -15; }
TN_NET_WEAK int64_t tn_net_close(int64_t h) { (void)h; return 0; }
TN_NET_WEAK int64_t tn_net_last_code(void) { return 0; }
TN_NET_WEAK int64_t tn_net_policy_new(int64_t p, int64_t r) { (void)p;(void)r; return -15; }
TN_NET_WEAK int64_t tn_net_policy_add(int64_t h, int64_t o, const uint8_t* a, int64_t f, int64_t s, int64_t b, int64_t e) { (void)h;(void)o;(void)a;(void)f;(void)s;(void)b;(void)e; return -15; }
TN_NET_WEAK int64_t tn_net_policy_check(int64_t h, int64_t o, const uint8_t* a, int64_t f, int64_t p, int64_t s, int64_t d) { (void)h;(void)o;(void)a;(void)f;(void)p;(void)s;(void)d; return -15; }
TN_NET_WEAK int64_t tn_net_policy_clone(int64_t h) { (void)h; return 0; }
TN_NET_WEAK int64_t tn_net_policy_release(int64_t h) { (void)h; return 0; }
TN_NET_WEAK int64_t tn_net_listen_options(const uint8_t* a, int64_t f, int64_t p, int64_t s, int64_t b, int64_t v) { (void)a;(void)f;(void)p;(void)s;(void)b;(void)v; return -15; }
TN_NET_WEAK int64_t tn_net_udp_bind(const uint8_t* a, int64_t f, int64_t p, int64_t s, int64_t v) { (void)a;(void)f;(void)p;(void)s;(void)v; return -15; }
TN_NET_WEAK int64_t tn_net_raw_bind(const uint8_t* a,int64_t f,int64_t s,int64_t p) { (void)a;(void)f;(void)s;(void)p; return -15; }
TN_NET_WEAK int64_t tn_net_udp_associate(int64_t h, const uint8_t* a, int64_t f, int64_t p, int64_t s) { (void)h;(void)a;(void)f;(void)p;(void)s; return -15; }
TN_NET_WEAK int64_t tn_net_udp_send(int64_t h, const uint8_t* d, int64_t n, const uint8_t* a, int64_t f, int64_t p, int64_t s, int64_t ms, int64_t t) { (void)h;(void)d;(void)n;(void)a;(void)f;(void)p;(void)s;(void)ms;(void)t; return -15; }
TN_NET_WEAK int64_t tn_net_udp_enable_packet_info(int64_t h) { (void)h; return -15; }
TN_NET_WEAK int64_t tn_net_udp_recv_packet(int64_t h, uint8_t* d, int64_t n, uint8_t* a, uint8_t* i, int64_t ms, int64_t t) { (void)h;(void)d;(void)n;(void)a;(void)i;(void)ms;(void)t; return -15; }
TN_NET_WEAK int64_t tn_net_udp_recv(int64_t h, uint8_t* d, int64_t n, uint8_t* a, int64_t ms, int64_t t) { (void)h;(void)d;(void)n;(void)a;(void)ms;(void)t; return -15; }
TN_NET_WEAK int64_t tn_net_set_option(int64_t h, int64_t o, int64_t v) { (void)h;(void)o;(void)v; return -15; }
TN_NET_WEAK int64_t tn_net_get_option(int64_t h, int64_t o) { (void)h;(void)o; return -15; }
TN_NET_WEAK int64_t tn_net_udp_multicast_source(int64_t h, int64_t f, int64_t o, const uint8_t* g, const uint8_t* s, const uint8_t* i, int64_t v) { (void)h;(void)f;(void)o;(void)g;(void)s;(void)i;(void)v; return -15; }
TN_NET_WEAK int64_t tn_net_udp_multicast_get(int64_t h, int64_t f, int64_t o) { (void)h;(void)f;(void)o; return -15; }
TN_NET_WEAK int64_t tn_net_udp_multicast(int64_t h, int64_t f, int64_t o, const uint8_t* g, const uint8_t* i, int64_t v) { (void)h;(void)f;(void)o;(void)g;(void)i;(void)v; return -15; }
TN_NET_WEAK int64_t tn_net_split(int64_t h) { (void)h; return -15; }
TN_NET_WEAK int64_t tn_net_close_half(int64_t h, int64_t w) { (void)h; (void)w; return 0; }
TN_NET_WEAK int64_t tn_net_idna_ascii(const char* name, int64_t length, char* result) { (void)name;(void)length;(void)result; return -15; }
TN_NET_WEAK int64_t tn_net_resolve(const uint8_t* n, int64_t l, int64_t p, int64_t ms, int64_t t) { (void)n;(void)l;(void)p;(void)ms;(void)t; return -15; }
TN_NET_WEAK int64_t tn_net_resolve_dns(const uint8_t* n, int64_t l, int64_t p, int64_t ms, int64_t t) { (void)n;(void)l;(void)p;(void)ms;(void)t; return -15; }
TN_NET_WEAK int64_t tn_net_resolve_dns_options(const uint8_t* n,int64_t l,int64_t p,int64_t ms,int64_t t,const uint8_t* o,int64_t ol) { (void)n;(void)l;(void)p;(void)ms;(void)t;(void)o;(void)ol; return -15; }
TN_NET_WEAK int64_t tn_net_doh_request(const uint8_t* h,int64_t hl,int64_t port,const uint8_t* p,int64_t pl,const uint8_t* q,int64_t ql,uint8_t* o,int64_t ol) { (void)h;(void)hl;(void)port;(void)p;(void)pl;(void)q;(void)ql;(void)o;(void)ol; return -15; }
TN_NET_WEAK int64_t tn_net_doh_response_new(void) { return -15; }
TN_NET_WEAK int64_t tn_net_doh_response_feed(int64_t h,const uint8_t* d,int64_t l,int64_t eof) { (void)h;(void)d;(void)l;(void)eof; return -15; }
TN_NET_WEAK int64_t tn_net_doh_response_body(int64_t h,uint8_t* o,int64_t cap) { (void)h;(void)o;(void)cap; return -15; }
TN_NET_WEAK void tn_net_doh_response_close(int64_t h) { (void)h; }
TN_NET_WEAK int64_t tn_net_dns_wire_query(const uint8_t* n,int64_t l,int64_t f,int64_t id,uint8_t* o,int64_t cap) { (void)n;(void)l;(void)f;(void)id;(void)o;(void)cap; return -15; }
TN_NET_WEAK int64_t tn_net_dns_wire_addresses(const uint8_t* q,int64_t l,const uint8_t* r,int64_t rl,uint8_t* o,int64_t cap) { (void)q;(void)l;(void)r;(void)rl;(void)o;(void)cap; return -15; }
TN_NET_WEAK int64_t tn_net_resolve_len(int64_t h) { (void)h; return -15; }
TN_NET_WEAK int64_t tn_net_resolve_addr(int64_t h, int64_t i, uint8_t* a) { (void)h;(void)i;(void)a; return -15; }
TN_NET_WEAK int64_t tn_net_resolve_close(int64_t h) { (void)h; return 0; }

/* What a foreign wait (`WaitForMultipleObjects`, `poll`) can wait on for a signaled token: the event handle
   on Windows, the read end of the pipe elsewhere; 0 for a polled token or none. A runtime fragment of a
   standard-library module (Phase 51 section 2.24) uses it to wait on its socket and the token together. */
int64_t tn_cancel_wait_handle(int64_t token) {
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    if (!t) return 0;
#if defined(_WIN32)
    return (int64_t)(intptr_t)t->event;
#else
    return t->fds[0] >= 0 ? (int64_t)t->fds[0] : 0;
#endif
}

/* A shared, lazily installed wake handle for a polled token. Publication
   and the flag check pair with signal so cancellation cannot be missed. */
int64_t tn_cancel_observe(int64_t token) {
    int64_t ready = tn_cancel_wait_handle(token);
    if (ready || !token) return ready;
    tn_cancel_token *t = (tn_cancel_token *)(intptr_t)token;
    int64_t observer = __atomic_load_n(&t->observer, __ATOMIC_SEQ_CST);
    if (!observer) {
        int64_t fresh = tn_cancel_new(1);
        if (!tn_cancel_wait_handle(fresh)) {
            tn_cancel_release(fresh);
            return 0;
        }
        if (__atomic_compare_exchange_n(&t->observer, &observer, fresh, 0,
                                        __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) observer = fresh;
        else tn_cancel_release(fresh);
    }
    if (__atomic_load_n(&t->flag, __ATOMIC_SEQ_CST)) tn_cancel_signal(observer);
    return tn_cancel_wait_handle(observer);
}

/* The blocking-region bracket as a call, for code in another object that cannot use the macro: the
   registered thread is marked blocked while `fn(arg)` runs (see `TN_GC_BLOCKING`). */
void tn_gc_blocking_call(void (*fn)(void*), void* arg) {
    TN_GC_BLOCKING(fn(arg));
}

/* Pipes (Phase 51 section 2.34): the two timed outcomes of a pipe read or write are result codes outside the range of
   the error kinds. */
#define TN_OS_PIPE_TIMED_OUT (-100)
#define TN_OS_PIPE_CANCELLED (-101)

#if defined(_WIN32)

typedef struct tn_os_child {
    HANDLE process;
    HANDLE job; /* the managed group, or 0 */
    unsigned long pid;
    HANDLE pipe[3];
    unsigned char* captured[2];
    size_t captured_len[2];
} tn_os_child;

typedef struct { wchar_t* d; size_t len, cap; } tn_os_wbuf;

static int tn_os_wpush(tn_os_wbuf* b, const wchar_t* s, size_t n) {
    if (b->len + n + 1 > b->cap) {
        size_t cap = b->cap ? b->cap : 256;
        wchar_t* grown;
        while (cap < b->len + n + 1) cap *= 2;
        grown = (wchar_t*)realloc(b->d, cap * sizeof(wchar_t));
        if (!grown) return 0;
        b->d = grown;
        b->cap = cap;
    }
    memcpy(b->d + b->len, s, n * sizeof(wchar_t));
    b->len += n;
    b->d[b->len] = 0;
    return 1;
}

static int tn_os_wpushc(tn_os_wbuf* b, wchar_t c) { return tn_os_wpush(b, &c, 1); }

/* One argument, quoted so that `CommandLineToArgvW` reads it back unchanged. */
static int tn_os_quote_arg(tn_os_wbuf* b, const wchar_t* a, size_t n) {
    size_t i = 0;
    int needs = (n == 0);
    for (i = 0; i < n; i++) {
        if (a[i] == L' ' || a[i] == L'\t' || a[i] == L'\n' || a[i] == L'\v' || a[i] == L'"') { needs = 1; break; }
    }
    if (!needs) return tn_os_wpush(b, a, n);
    if (!tn_os_wpushc(b, L'"')) return 0;
    i = 0;
    for (;;) {
        size_t bs = 0, k;
        while (i < n && a[i] == L'\\') { bs++; i++; }
        if (i == n) {
            for (k = 0; k < bs * 2; k++) if (!tn_os_wpushc(b, L'\\')) return 0;
            break;
        }
        if (a[i] == L'"') {
            for (k = 0; k < bs * 2 + 1; k++) if (!tn_os_wpushc(b, L'\\')) return 0;
            if (!tn_os_wpushc(b, L'"')) return 0;
        } else {
            for (k = 0; k < bs; k++) if (!tn_os_wpushc(b, L'\\')) return 0;
            if (!tn_os_wpushc(b, a[i])) return 0;
        }
        i++;
    }
    return tn_os_wpushc(b, L'"');
}

static int tn_os_env_cmp(const void* x, const void* y) {
    return _wcsicmp(*(wchar_t* const*)x, *(wchar_t* const*)y);
}

/* The environment block: the parent's variables (unless cleared) with the overrides applied,
   sorted by name as `CreateProcessW` expects. Returns a malloc'd double-NUL-terminated block. */
static wchar_t* tn_os_env_block(const unsigned char* env, size_t env_len, int clear) {
    wchar_t** list = 0;
    size_t count = 0, cap = 0, i, total = 0;
    wchar_t* block = 0;
    wchar_t* out;
    int ok = 1;
    if (!clear) {
        wchar_t* parent = GetEnvironmentStringsW();
        if (parent) {
            const wchar_t* p = parent;
            while (*p) {
                size_t n = wcslen(p);
                if (count == cap) {
                    size_t ncap = cap ? cap * 2 : 64;
                    wchar_t** g = (wchar_t**)realloc(list, ncap * sizeof(wchar_t*));
                    if (!g) { ok = 0; break; }
                    list = g;
                    cap = ncap;
                }
                list[count] = (wchar_t*)malloc((n + 1) * sizeof(wchar_t));
                if (!list[count]) { ok = 0; break; }
                memcpy(list[count], p, (n + 1) * sizeof(wchar_t));
                count++;
                p += n + 1;
            }
            FreeEnvironmentStringsW(parent);
        }
    }
    {
        const unsigned char* at = env;
        const unsigned char* end = env + env_len;
        const unsigned char *name, *value;
        size_t nn, vn;
        int unset;
        while (ok && tn_os_env_next(&at, end, &name, &nn, &value, &vn, &unset)) {
            size_t wn, wv, k;
            wchar_t* wname = tn_os_wide_from_wtf8(name, nn, &wn);
            wchar_t* wvalue = tn_os_wide_from_wtf8(value, vn, &wv);
            wchar_t* entry;
            if (!wname || !wvalue) { free(wname); free(wvalue); ok = 0; break; }
            if (unset) {
                for (k = 0; k < count; k++) {
                    if (wcslen(list[k]) > wn && list[k][wn] == L'=' && _wcsnicmp(list[k], wname, wn) == 0) {
                        free(list[k]);
                        memmove(list + k, list + k + 1, (count - k - 1) * sizeof(wchar_t*));
                        count--;
                        break;
                    }
                }
                free(wname);
                free(wvalue);
                continue;
            }
            entry = (wchar_t*)malloc((wn + 1 + wv + 1) * sizeof(wchar_t));
            if (!entry) { free(wname); free(wvalue); ok = 0; break; }
            memcpy(entry, wname, wn * sizeof(wchar_t));
            entry[wn] = L'=';
            memcpy(entry + wn + 1, wvalue, wv * sizeof(wchar_t));
            entry[wn + 1 + wv] = 0;
            free(wname);
            free(wvalue);
            for (k = 0; k < count; k++) {
                if (_wcsnicmp(list[k], entry, wn + 1) == 0) break;
            }
            if (k < count) {
                free(list[k]);
                list[k] = entry;
            } else {
                if (count == cap) {
                    size_t ncap = cap ? cap * 2 : 64;
                    wchar_t** g = (wchar_t**)realloc(list, ncap * sizeof(wchar_t*));
                    if (!g) { free(entry); ok = 0; break; }
                    list = g;
                    cap = ncap;
                }
                list[count++] = entry;
            }
        }
    }
    if (ok) {
        if (count > 1) qsort(list, count, sizeof(wchar_t*), tn_os_env_cmp);
        for (i = 0; i < count; i++) total += wcslen(list[i]) + 1;
        block = (wchar_t*)malloc((total + 2) * sizeof(wchar_t));
        if (block) {
            out = block;
            for (i = 0; i < count; i++) {
                size_t n = wcslen(list[i]) + 1;
                memcpy(out, list[i], n * sizeof(wchar_t));
                out += n;
            }
            if (count == 0) *out++ = 0;
            *out = 0;
        }
    }
    for (i = 0; i < count; i++) free(list[i]);
    free(list);
    return block;
}

/* A handle the child may inherit: a duplicate of the parent's standard stream, or the null device
   when the parent has none. */
static HANDLE tn_os_inheritable_std(DWORD which) {
    HANDLE source = GetStdHandle(which);
    HANDLE dup = INVALID_HANDLE_VALUE;
    SECURITY_ATTRIBUTES sa;
    sa.nLength = sizeof(sa);
    sa.lpSecurityDescriptor = 0;
    sa.bInheritHandle = TRUE;
    if (source && source != INVALID_HANDLE_VALUE) {
        if (DuplicateHandle(GetCurrentProcess(), source, GetCurrentProcess(), &dup, 0, TRUE, DUPLICATE_SAME_ACCESS)) {
            return dup;
        }
    }
    return CreateFileW(L"NUL", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa,
                       OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
}

static HANDLE tn_os_null_device(void) {
    SECURITY_ATTRIBUTES sa;
    sa.nLength = sizeof(sa);
    sa.lpSecurityDescriptor = 0;
    sa.bInheritHandle = TRUE;
    return CreateFileW(L"NUL", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa,
                       OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, 0);
}

int64_t tn_os_process_spawn(uint64_t prog, uint64_t prog_len, uint64_t args, uint64_t args_len,
                    uint64_t env, uint64_t env_len, uint64_t cwd, uint64_t cwd_len, uint64_t flags,
                    int64_t file_in, int64_t file_out, int64_t file_err) {
    const unsigned char* program = (const unsigned char*)(uintptr_t)prog;
    tn_os_wbuf cmd = {0, 0, 0};
    wchar_t* wprog = 0;
    wchar_t* wcwd = 0;
    wchar_t* envblock = 0;
    HANDLE child_end[3] = {INVALID_HANDLE_VALUE, INVALID_HANDLE_VALUE, INVALID_HANDLE_VALUE};
    HANDLE parent_end[3] = {INVALID_HANDLE_VALUE, INVALID_HANDLE_VALUE, INVALID_HANDLE_VALUE};
    HANDLE spare = INVALID_HANDLE_VALUE;
    HANDLE job = 0;
    HANDLE inherited[4];
    DWORD inherited_count = 0;
    STARTUPINFOEXW si;
    PROCESS_INFORMATION pi;
    LPPROC_THREAD_ATTRIBUTE_LIST attrs = 0;
    SIZE_T attr_size = 0;
    tn_os_child* child = 0;
    int64_t result;
    int stream;
    BOOL created;
    size_t wn;
    tn_os_ok();
    if (prog_len == 0 || tn_os_has_nul(program, (size_t)prog_len)) return tn_os_err(TN_OSK_INVALID_PATH, 0);
    wprog = tn_os_wide_from_wtf8(program, (size_t)prog_len, &wn);
    if (!wprog) return tn_os_err(TN_OSK_INVALID_PATH, 0);
    if (!tn_os_quote_arg(&cmd, wprog, wn)) { result = tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY); goto done; }
    {
        const unsigned char* at = (const unsigned char*)(uintptr_t)args;
        const unsigned char* end = at + args_len;
        const unsigned char* bytes;
        size_t n;
        while (tn_os_pack_next(&at, end, &bytes, &n)) {
            size_t an;
            wchar_t* wa;
            if (tn_os_has_nul(bytes, n)) { result = tn_os_err(TN_OSK_INVALID_PATH, 0); goto done; }
            wa = tn_os_wide_from_wtf8(bytes, n, &an);
            if (!wa) { result = tn_os_err(TN_OSK_INVALID_PATH, 0); goto done; }
            if (!tn_os_wpushc(&cmd, L' ') || !tn_os_quote_arg(&cmd, wa, an)) {
                free(wa);
                result = tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY);
                goto done;
            }
            free(wa);
        }
    }
    if (cwd_len > 0) {
        size_t cn;
        if (tn_os_has_nul((const unsigned char*)(uintptr_t)cwd, (size_t)cwd_len)) { result = tn_os_err(TN_OSK_INVALID_PATH, 0); goto done; }
        wcwd = tn_os_wide_from_wtf8((const unsigned char*)(uintptr_t)cwd, (size_t)cwd_len, &cn);
        if (!wcwd) { result = tn_os_err(TN_OSK_INVALID_PATH, 0); goto done; }
    }
    if (env_len > 0 || (flags & TN_OSP_ENV_CLEAR)) {
        envblock = tn_os_env_block((const unsigned char*)(uintptr_t)env, (size_t)env_len, (flags & TN_OSP_ENV_CLEAR) != 0);
        if (!envblock) { result = tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY); goto done; }
    }
    for (stream = 0; stream < 3; stream++) {
        unsigned mode = (unsigned)((flags >> (stream * 2)) & 3);
        int64_t file = stream == 0 ? file_in : stream == 1 ? file_out : file_err;
        if (file >= 0) {
            /* A file-backed stream: the child gets its own inheritable duplicate of the handle, so
               the parent's `File` stays open and independent. */
            if (!DuplicateHandle(GetCurrentProcess(), (HANDLE)(intptr_t)file, GetCurrentProcess(), &child_end[stream], 0, TRUE, DUPLICATE_SAME_ACCESS)) {
                child_end[stream] = INVALID_HANDLE_VALUE;
            }
        } else if (mode == TN_OSP_PIPE) {
            SECURITY_ATTRIBUTES sa;
            HANDLE r = INVALID_HANDLE_VALUE, w = INVALID_HANDLE_VALUE;
            sa.nLength = sizeof(sa);
            sa.lpSecurityDescriptor = 0;
            sa.bInheritHandle = TRUE;
            if (!CreatePipe(&r, &w, &sa, 0)) { result = tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError()); goto done; }
            /* stdin: the child reads, the parent writes; the other two: the reverse. */
            child_end[stream] = stream == 0 ? r : w;
            parent_end[stream] = stream == 0 ? w : r;
            SetHandleInformation(parent_end[stream], HANDLE_FLAG_INHERIT, 0);
        } else if (mode == TN_OSP_CLOSE) {
            /* The child gets no handle for this stream. */
            continue;
        } else if (mode == TN_OSP_DISCARD) {
            child_end[stream] = tn_os_null_device();
        } else {
            child_end[stream] = tn_os_inheritable_std(stream == 0 ? STD_INPUT_HANDLE : stream == 1 ? STD_OUTPUT_HANDLE : STD_ERROR_HANDLE);
        }
        if (child_end[stream] == INVALID_HANDLE_VALUE) { result = tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError()); goto done; }
    }
    for (stream = 0; stream < 3; stream++) {
        if (child_end[stream] != INVALID_HANDLE_VALUE) inherited[inherited_count++] = child_end[stream];
    }
    if (inherited_count == 0) {
        /* Every stream is closed: the handle list may not be empty, so it names a spare null device
           that the child inherits and never uses. */
        spare = tn_os_null_device();
        if (spare == INVALID_HANDLE_VALUE) { result = tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError()); goto done; }
        inherited[inherited_count++] = spare;
    }
    memset(&si, 0, sizeof(si));
    si.StartupInfo.cb = sizeof(si);
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = child_end[0] == INVALID_HANDLE_VALUE ? 0 : child_end[0];
    si.StartupInfo.hStdOutput = child_end[1] == INVALID_HANDLE_VALUE ? 0 : child_end[1];
    si.StartupInfo.hStdError = child_end[2] == INVALID_HANDLE_VALUE ? 0 : child_end[2];
    InitializeProcThreadAttributeList(0, 1, 0, &attr_size);
    attrs = (LPPROC_THREAD_ATTRIBUTE_LIST)malloc(attr_size);
    if (!attrs || !InitializeProcThreadAttributeList(attrs, 1, 0, &attr_size)) {
        free(attrs);
        attrs = 0;
        result = tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError());
        goto done;
    }
    if (!UpdateProcThreadAttribute(attrs, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, inherited, inherited_count * sizeof(HANDLE), 0, 0)) {
        result = tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError());
        goto done;
    }
    si.lpAttributeList = attrs;
    memset(&pi, 0, sizeof(pi));
    if (flags & TN_OSP_GROUP) {
        /* A Job Object that ends its members when the last handle to it closes. The child is created
           suspended and assigned before it runs, so it cannot start a descendant outside the job. */
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits;
        job = CreateJobObjectW(0, 0);
        if (!job) { result = tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError()); goto done; }
        memset(&limits, 0, sizeof(limits));
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if (!SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits, sizeof(limits))) {
            result = tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError());
            goto done;
        }
    }
    created = CreateProcessW(0, cmd.d, 0, 0, TRUE,
                             EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | (job ? CREATE_SUSPENDED : 0),
                             envblock, wcwd, &si.StartupInfo, &pi);
    if (!created) {
        DWORD e = GetLastError();
        /* `ERROR_DIRECTORY`: the working directory does not exist, which is `NotFound` as on POSIX. */
        result = tn_os_err(e == 267 ? TN_OSK_NOT_FOUND : tn_os_kind_win32(e), (int32_t)e);
        goto done;
    }
    if (job) {
        if (!AssignProcessToJobObject(job, pi.hProcess)) {
            DWORD e = GetLastError();
            TerminateProcess(pi.hProcess, 1);
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
            result = tn_os_err(tn_os_kind_win32(e), (int32_t)e);
            goto done;
        }
        ResumeThread(pi.hThread);
    }
    CloseHandle(pi.hThread);
    child = (tn_os_child*)calloc(1, sizeof(tn_os_child));
    if (!child) {
        TerminateProcess(pi.hProcess, 1);
        CloseHandle(pi.hProcess);
        result = tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY);
        goto done;
    }
    child->process = pi.hProcess;
    child->job = job;
    job = 0;
    child->pid = pi.dwProcessId;
    for (stream = 0; stream < 3; stream++) {
        child->pipe[stream] = parent_end[stream];
        parent_end[stream] = INVALID_HANDLE_VALUE;
    }
    result = (int64_t)(intptr_t)child;
done:
    for (stream = 0; stream < 3; stream++) {
        if (child_end[stream] != INVALID_HANDLE_VALUE) CloseHandle(child_end[stream]);
        if (parent_end[stream] != INVALID_HANDLE_VALUE) CloseHandle(parent_end[stream]);
    }
    if (spare != INVALID_HANDLE_VALUE) CloseHandle(spare);
    if (job) CloseHandle(job);
    if (attrs) {
        DeleteProcThreadAttributeList(attrs);
        free(attrs);
    }
    free(cmd.d);
    free(wprog);
    free(wcwd);
    free(envblock);
    return result;
}

static void tn_os_child_free(tn_os_child* c) {
    int i;
    for (i = 0; i < 3; i++) {
        if (c->pipe[i] != INVALID_HANDLE_VALUE) CloseHandle(c->pipe[i]);
    }
    if (c->process) CloseHandle(c->process);
    /* The last handle to a job with KILL_ON_JOB_CLOSE ends every process still in it. */
    if (c->job) CloseHandle(c->job);
    free(c->captured[0]);
    free(c->captured[1]);
    free(c);
}

int64_t tn_os_child_id(int64_t child) { return (int64_t)((tn_os_child*)(intptr_t)child)->pid; }

int64_t tn_os_child_read(int64_t child, uint64_t which, uint64_t dest, uint64_t cap) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    DWORD got = 0;
    BOOL ok = FALSE;
    tn_os_ok();
    if (which < 1 || which > 2 || c->pipe[which] == INVALID_HANDLE_VALUE) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    if (cap == 0) return 0;
    if (cap > 0x7FFFFFFF) cap = 0x7FFFFFFF;
    TN_GC_BLOCKING(ok = ReadFile(c->pipe[which], (void*)(uintptr_t)dest, (DWORD)cap, &got, 0));
    if (!ok) {
        DWORD e = GetLastError();
        if (e == ERROR_BROKEN_PIPE) return 0;
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return (int64_t)got;
}

int64_t tn_os_child_write(int64_t child, uint64_t src, uint64_t len) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    DWORD put = 0;
    BOOL ok = FALSE;
    tn_os_ok();
    if (c->pipe[0] == INVALID_HANDLE_VALUE) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    if (len == 0) return 0;
    if (len > 0x7FFFFFFF) len = 0x7FFFFFFF;
    TN_GC_BLOCKING(ok = WriteFile(c->pipe[0], (const void*)(uintptr_t)src, (DWORD)len, &put, 0));
    if (!ok) {
        DWORD e = GetLastError();
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return (int64_t)put;
}

int64_t tn_os_child_close_stdin(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_os_ok();
    if (c->pipe[0] != INVALID_HANDLE_VALUE) {
        CloseHandle(c->pipe[0]);
        c->pipe[0] = INVALID_HANDLE_VALUE;
    }
    return 0;
}

static int64_t tn_os_child_reap(tn_os_child* c) {
    DWORD code = 0;
    DWORD waited = WAIT_FAILED;
    int64_t result;
    TN_GC_BLOCKING(waited = WaitForSingleObject(c->process, INFINITE));
    if (waited != WAIT_OBJECT_0 || !GetExitCodeProcess(c->process, &code)) {
        DWORD e = GetLastError();
        result = tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    } else {
        result = (int64_t)code;
    }
    return result;
}

/* Waits up to `timeout_ms` (a negative value is no limit) for the child to end, without reaping it or
   releasing its record: 1 when it has ended, 0 when it is still running, a negative error otherwise.
   The deadline of `ChildProcess.wait_until`. */
int64_t tn_os_child_poll_c(int64_t child, int64_t timeout_ms, int64_t token) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    int64_t start = tn_clock_monotonic_ns();
    tn_os_ok();
    for (;;) {
        HANDLE handles[2];
        DWORD n = 1;
        DWORD waited = WAIT_FAILED;
        DWORD span = INFINITE;
        int64_t left = -1;
        handles[0] = c->process;
        if (t && t->event) handles[n++] = t->event;
        if (timeout_ms >= 0) {
            left = timeout_ms - (tn_clock_monotonic_ns() - start) / 1000000;
            if (left < 0) left = 0;
            span = left > 0x7FFFFFFE ? 0x7FFFFFFE : (DWORD)left;
        }
        /* A polled token is read every step; a set one is observed at once. */
        if (t && !t->event && span > 50) span = 50;
        if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) span = 0;
        TN_GC_BLOCKING(waited = WaitForMultipleObjects(n, handles, FALSE, span));
        /* The lowest index wins, so a child that has ended beats a set token. */
        if (waited == WAIT_OBJECT_0) return 1;
        if (n == 2 && waited == WAIT_OBJECT_0 + 1) return 2;
        if (waited != WAIT_TIMEOUT) {
            DWORD e = GetLastError();
            return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
        }
        if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) return 2;
        if (timeout_ms >= 0 && left == 0) return 0;
    }
}

int64_t tn_os_child_poll(int64_t child, int64_t timeout_ms) {
    return tn_os_child_poll_c(child, timeout_ms, 0);
}

/* Pipes (Phase 51 section 2.34). An end is a synchronous anonymous-pipe handle, because a child must receive a
   synchronous one and a pair is made before the program knows which end goes to a child. A plain read or write blocks
   in the system call; a timed one polls (`PeekNamedPipe`, `PIPE_NOWAIT`) on a high-resolution timer of about 1 ms,
   waiting together with the token's event. */
#ifndef CREATE_WAITABLE_TIMER_HIGH_RESOLUTION
#define CREATE_WAITABLE_TIMER_HIGH_RESOLUTION 0x00000002
#endif

static HANDLE tn_os_pipe_timer(void) {
    HANDLE h = CreateWaitableTimerExW(0, 0, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    if (!h) h = CreateWaitableTimerExW(0, 0, 0, TIMER_ALL_ACCESS);
    return h;
}

/* One short wait: about a millisecond, or until the token's event is raised. */
static void tn_os_pipe_tick(HANDLE timer, tn_cancel_token* t) {
    HANDLE handles[2];
    DWORD n = 0;
    DWORD span = 1;
    if (timer) {
        LARGE_INTEGER due;
        due.QuadPart = -10000;
        if (SetWaitableTimer(timer, &due, 0, 0, 0, 0)) {
            handles[n++] = timer;
            span = 50;
        }
    }
    if (t && t->event) handles[n++] = t->event;
    if (n == 0) {
        TN_GC_BLOCKING(Sleep(1));
        return;
    }
    TN_GC_BLOCKING(WaitForMultipleObjects(n, handles, FALSE, span));
}

static int64_t tn_os_pipe_win_error(DWORD e) {
    return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
}

"#,
    include_str!("pipeline_win.c"),
    r#"
/* The room a write end still has: `NtQueryInformationFile(FilePipeLocalInformation)` reports the write quota
   left and the pipe state. Zero quota can also indicate a queued read. Never issue a zero-quota write
   unless switching to PIPE_NOWAIT succeeds: a full pipe refuses that switch with ERROR_PIPE_BUSY. */
typedef struct {
    ULONG NamedPipeType, NamedPipeConfiguration, MaximumInstances, CurrentInstances, InboundQuota,
          ReadDataAvailable, OutboundQuota, WriteQuotaAvailable, NamedPipeState, NamedPipeEnd;
} tn_nt_pipe_local;
static tn_nt_set_fn tn_nt_query_ptr = 0;
static int tn_nt_query_loaded = 0;

static tn_nt_set_fn tn_nt_query_resolve(void) {
    if (!tn_nt_query_loaded) {
        HMODULE m = GetModuleHandleW(L"ntdll.dll");
        tn_nt_query_ptr = m ? (tn_nt_set_fn)(void*)GetProcAddress(m, "NtQueryInformationFile") : 0;
        tn_nt_query_loaded = 1;
    }
    return tn_nt_query_ptr;
}

int64_t tn_os_pipe_create(uint64_t dest) {
    HANDLE r = INVALID_HANDLE_VALUE;
    HANDLE w = INVALID_HANDLE_VALUE;
    SECURITY_ATTRIBUTES sa;
    tn_os_ok();
    sa.nLength = sizeof(sa);
    sa.lpSecurityDescriptor = 0;
    sa.bInheritHandle = FALSE;
    if (!CreatePipe(&r, &w, &sa, 65536)) return tn_os_pipe_win_error(GetLastError());
    ((int64_t*)(uintptr_t)dest)[0] = (int64_t)(intptr_t)r;
    ((int64_t*)(uintptr_t)dest)[1] = (int64_t)(intptr_t)w;
    return 0;
}

int64_t tn_os_pipe_close(int64_t h) {
    tn_os_ok();
    tn_pipe_owner *owner = tn_pipe_owned(h);
    if (owner) return tn_pipe_owner_close(owner);
    if (!CloseHandle((HANDLE)(intptr_t)h)) return tn_os_pipe_win_error(GetLastError());
    return 0;
}

int64_t tn_os_pipe_read(int64_t h, uint64_t dest, uint64_t cap, int64_t timeout_ms, int64_t token) {
    HANDLE pipe = (HANDLE)(intptr_t)h;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    HANDLE timer = 0;
    int64_t start;
    int64_t result;
    tn_os_ok();
    if (cap == 0) return 0;
    tn_pipe_owner *owner = tn_pipe_owned(h);
    if (owner) return tn_pipe_transfer(owner, (void *)(uintptr_t)dest, cap, 0);
    if (cap > 0x7FFFFFFF) cap = 0x7FFFFFFF;
    if (timeout_ms < 0 && !t) {
        DWORD got = 0;
        BOOL ok = FALSE;
        TN_GC_BLOCKING(ok = ReadFile(pipe, (void*)(uintptr_t)dest, (DWORD)cap, &got, 0));
        if (!ok) {
            DWORD e = GetLastError();
            if (e == ERROR_BROKEN_PIPE) return 0;
            return tn_os_pipe_win_error(e);
        }
        return (int64_t)got;
    }
    start = tn_clock_monotonic_ns();
    for (;;) {
        DWORD avail = 0;
        if (!PeekNamedPipe(pipe, 0, 0, 0, &avail, 0)) {
            DWORD e = GetLastError();
            result = e == ERROR_BROKEN_PIPE ? 0 : tn_os_pipe_win_error(e);
            break;
        }
        if (avail > 0) {
            DWORD got = 0;
            DWORD n = avail < cap ? avail : (DWORD)cap;
            /* Data is there, so this does not block; it wins over an expired deadline and a set token. */
            if (!ReadFile(pipe, (void*)(uintptr_t)dest, n, &got, 0)) {
                DWORD e = GetLastError();
                result = e == ERROR_BROKEN_PIPE ? 0 : tn_os_pipe_win_error(e);
            } else {
                result = (int64_t)got;
            }
            break;
        }
        if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) { result = TN_OS_PIPE_CANCELLED; break; }
        if (timeout_ms >= 0 && tn_clock_monotonic_ns() - start >= timeout_ms * 1000000) { result = TN_OS_PIPE_TIMED_OUT; break; }
        if (!timer) timer = tn_os_pipe_timer();
        tn_os_pipe_tick(timer, t);
    }
    if (timer) CloseHandle(timer);
    return result;
}

int64_t tn_os_pipe_write(int64_t h, uint64_t src, uint64_t len, int64_t timeout_ms, int64_t token) {
    HANDLE pipe = (HANDLE)(intptr_t)h;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    HANDLE timer = 0;
    int64_t start;
    int64_t result;
    tn_os_ok();
    if (len == 0) return 0;
    tn_pipe_owner *owner = tn_pipe_owned(h);
    if (owner) return tn_pipe_transfer(owner, (void *)(uintptr_t)src, len, 1);
    if (len > 0x7FFFFFFF) len = 0x7FFFFFFF;
    if (timeout_ms < 0 && !t) {
        DWORD put = 0;
        BOOL ok = FALSE;
        TN_GC_BLOCKING(ok = WriteFile(pipe, (const void*)(uintptr_t)src, (DWORD)len, &put, 0));
        if (!ok) return tn_os_pipe_win_error(GetLastError());
        return (int64_t)put;
    }
    {
        tn_nt_set_fn query = tn_nt_query_resolve();
        if (!query) return tn_os_err(TN_OSK_UNSUPPORTED, 0);
        start = tn_clock_monotonic_ns();
        for (;;) {
            tn_nt_pipe_local info;
            tn_nt_iosb io;
            LONG st;
            memset(&info, 0, sizeof(info));
            memset(&io, 0, sizeof(io));
            st = query(pipe, &io, &info, sizeof(info), 24);
            if (st < 0) { result = tn_os_err(TN_OSK_OTHER, (int32_t)st); break; }
            if (info.WriteQuotaAvailable == 0 && info.NamedPipeState != 4) {
                // A reader waiting for the entire quota can otherwise starve
                // the writer indefinitely. Restore blocking mode before return.
                DWORD mode = PIPE_NOWAIT;
                if (SetNamedPipeHandleState(pipe, &mode, NULL, NULL)) {
                    DWORD put = 0;
                    BOOL ok = WriteFile(pipe, (const void*)(uintptr_t)src, (DWORD)len, &put, NULL);
                    DWORD error = ok ? ERROR_SUCCESS : GetLastError();
                    mode = PIPE_WAIT;
                    if (!SetNamedPipeHandleState(pipe, &mode, NULL, NULL)) { result = tn_os_pipe_win_error(GetLastError()); break; }
                    if (put) { result = (int64_t)put; break; }
                    if (!ok && error != ERROR_NO_DATA) { result = tn_os_pipe_win_error(error); break; }
                } else {
                    DWORD error = GetLastError();
                    if (error != ERROR_PIPE_BUSY) { result = tn_os_pipe_win_error(error); break; }
                }
            } else {
                /* Either the bytes fit, so the write does not block, or the reader has gone and the write reports it
                   at once (state 4 is `FILE_PIPE_CLOSING_STATE`). */
                DWORD put = 0;
                DWORD n = info.WriteQuotaAvailable == 0 ? 1 : (info.WriteQuotaAvailable < len ? info.WriteQuotaAvailable : (DWORD)len);
                if (!WriteFile(pipe, (const void*)(uintptr_t)src, n, &put, 0)) result = tn_os_pipe_win_error(GetLastError());
                else result = (int64_t)put;
                break;
            }
            if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) { result = TN_OS_PIPE_CANCELLED; break; }
            if (timeout_ms >= 0 && tn_clock_monotonic_ns() - start >= timeout_ms * 1000000) { result = TN_OS_PIPE_TIMED_OUT; break; }
            if (!timer) timer = tn_os_pipe_timer();
            tn_os_pipe_tick(timer, t);
        }
    }
    if (timer) CloseHandle(timer);
    return result;
}

int64_t tn_os_child_wait(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    int64_t result;
    tn_os_ok();
    /* The child's own input ends here: waiting on a child that is blocked reading its stdin
       must not deadlock on a pipe this process still holds open. */
    tn_os_child_close_stdin(child);
    result = tn_os_child_reap(c);
    tn_os_child_free(c);
    return result;
}

/* Ends the child, and with a managed group every process still in the job. */
static void tn_os_stop_handles(HANDLE process, HANDLE job) {
    if (job) TerminateJobObject(job, 1);
    else TerminateProcess(process, 1);
}

int64_t tn_os_child_kill(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    int64_t result;
    tn_os_ok();
    tn_os_stop_handles(c->process, c->job);
    result = tn_os_child_reap(c);
    tn_os_child_free(c);
    return result;
}

int64_t tn_os_child_detach(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_os_ok();
    if (c->job) {
        /* A detached child and its group keep running: the job stops ending its members. */
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION limits;
        memset(&limits, 0, sizeof(limits));
        SetInformationJobObject(c->job, JobObjectExtendedLimitInformation, &limits, sizeof(limits));
    }
    tn_os_child_free(c);
    return 0;
}

/* Ends the child without waiting for it or releasing its record (`RunningChild.stop`). */
int64_t tn_os_child_terminate(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_os_ok();
    tn_os_stop_handles(c->process, c->job);
    return 0;
}

/* Asks the child to end (section 2.20). Windows has no equivalent a child is guaranteed to see
   (a console control event needs a console and a process group of its own), so it is `Unsupported`. */
int64_t tn_os_child_request_stop(int64_t child) {
    (void)child;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}

typedef struct {
    HANDLE pipe;
    HANDLE process;
    HANDLE job;
    unsigned char* data;
    size_t len, cap;
    uint64_t limit;
    int unlimited;
    int over;
    int in_collector; /* the thread is registered with the collector: use a blocking region */
} tn_os_drain;

static void tn_os_drain_run(tn_os_drain* d) {
    unsigned char buf[4096];
    for (;;) {
        DWORD got = 0;
        BOOL ok = FALSE;
        size_t take;
        if (d->in_collector) {
            TN_GC_BLOCKING(ok = ReadFile(d->pipe, buf, sizeof(buf), &got, 0));
        } else {
            ok = ReadFile(d->pipe, buf, sizeof(buf), &got, 0);
        }
        if (!ok || got == 0) break;
        if (d->over) continue;
        take = got;
        if (!d->unlimited && (uint64_t)d->len + take > d->limit) {
            take = (size_t)(d->limit - (uint64_t)d->len);
            d->over = 1;
        }
        if (take > 0) {
            if (d->len + take > d->cap) {
                size_t cap = d->cap ? d->cap : 4096;
                unsigned char* grown;
                while (cap < d->len + take) cap *= 2;
                grown = (unsigned char*)realloc(d->data, cap);
                if (!grown) { d->over = 1; tn_os_stop_handles(d->process, d->job); continue; }
                d->data = grown;
                d->cap = cap;
            }
            memcpy(d->data + d->len, buf, take);
            d->len += take;
        }
        /* Past the limit the child is stopped; the rest of the pipe is read and dropped. */
        if (d->over) tn_os_stop_handles(d->process, d->job);
    }
}

static DWORD WINAPI tn_os_drain_thread(LPVOID p) {
    tn_os_drain_run((tn_os_drain*)p);
    return 0;
}

/* With a managed group: when the direct child ends, the group ends too, so a descendant that holds a
   captured stream open cannot keep `collect` waiting. */
typedef struct { HANDLE process; HANDLE job; HANDLE stop; } tn_os_watch;

static DWORD WINAPI tn_os_watch_thread(LPVOID p) {
    tn_os_watch* w = (tn_os_watch*)p;
    HANDLE handles[2];
    handles[0] = w->process;
    handles[1] = w->stop;
    if (WaitForMultipleObjects(2, handles, FALSE, INFINITE) == WAIT_OBJECT_0) TerminateJobObject(w->job, 1);
    return 0;
}

/* The deadline of a capture: ends the child (and its group) when `ms` pass while it is still running. */
typedef struct { HANDLE process; HANDLE job; HANDLE stop; HANDLE event; volatile int32_t* flag; DWORD ms; volatile LONG fired; } tn_os_timer;

/* `fired` is 1 when the deadline passed and 2 when the token was set, in either case with the child still running. */
static DWORD WINAPI tn_os_timer_thread(LPVOID p) {
    tn_os_timer* t = (tn_os_timer*)p;
    ULONGLONG begin = GetTickCount64();
    for (;;) {
        HANDLE handles[3];
        DWORD n = 0;
        DWORD span = INFINITE;
        DWORD waited;
        handles[n++] = t->stop;
        handles[n++] = t->process;
        if (t->event) handles[n++] = t->event;
        if (t->ms != INFINITE) {
            ULONGLONG used = GetTickCount64() - begin;
            span = used >= t->ms ? 0 : (DWORD)(t->ms - used);
        }
        if (t->flag && !t->event && span > 50) span = 50;
        if (t->flag && __atomic_load_n(t->flag, __ATOMIC_ACQUIRE)) span = 0;
        waited = WaitForMultipleObjects(n, handles, FALSE, span);
        if (waited == WAIT_OBJECT_0 || waited == WAIT_OBJECT_0 + 1) return 0;
        if (n == 3 && waited == WAIT_OBJECT_0 + 2) {
            InterlockedExchange(&t->fired, 2);
            tn_os_stop_handles(t->process, t->job);
            return 0;
        }
        if (waited != WAIT_TIMEOUT) return 0;
        if (t->flag && __atomic_load_n(t->flag, __ATOMIC_ACQUIRE)) {
            InterlockedExchange(&t->fired, 2);
            tn_os_stop_handles(t->process, t->job);
            return 0;
        }
        if (t->ms != INFINITE && GetTickCount64() - begin >= t->ms) {
            InterlockedExchange(&t->fired, 1);
            tn_os_stop_handles(t->process, t->job);
            return 0;
        }
    }
}

/* Drains the child's piped stdout and stderr concurrently into bounded buffers. Answers a mask of
   the streams that exceeded their limit (1 stdout, 2 stderr) plus 4 when `timeout_ms` (negative: none)
   passed while the child was still running; the child is terminated in either case. */
int64_t tn_os_child_collect_c(int64_t child, uint64_t out_limit, uint64_t err_limit, uint64_t unlimited_mask, int64_t timeout_ms, int64_t token) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_cancel_token* tk = (tn_cancel_token*)(intptr_t)token;
    tn_os_drain out, err;
    HANDLE thread = 0;
    HANDLE watcher = 0;
    HANDLE timer_thread = 0;
    tn_os_timer timer;
    tn_os_watch watch;
    int64_t mask = 0;
    tn_os_ok();
    memset(&timer, 0, sizeof(timer));
    memset(&watch, 0, sizeof(watch));
    memset(&out, 0, sizeof(out));
    memset(&err, 0, sizeof(err));
    out.pipe = c->pipe[1];
    out.process = c->process;
    out.job = c->job;
    out.limit = out_limit;
    out.unlimited = (unlimited_mask & 1) != 0;
    out.in_collector = 1;
    err.pipe = c->pipe[2];
    err.process = c->process;
    err.job = c->job;
    err.limit = err_limit;
    err.unlimited = (unlimited_mask & 2) != 0;
    err.in_collector = 0;
    if (c->pipe[1] == INVALID_HANDLE_VALUE || c->pipe[2] == INVALID_HANDLE_VALUE) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    thread = CreateThread(0, 0, tn_os_drain_thread, &err, 0, 0);
    if (!thread) {
        DWORD e = GetLastError();
        return tn_os_err(TN_OSK_OTHER, (int32_t)e);
    }
    if (c->job) {
        watch.process = c->process;
        watch.job = c->job;
        watch.stop = CreateEventW(0, TRUE, FALSE, 0);
        if (watch.stop) watcher = CreateThread(0, 0, tn_os_watch_thread, &watch, 0, 0);
    }
    if (timeout_ms >= 0 || tk) {
        timer.process = c->process;
        timer.job = c->job;
        timer.event = tk ? tk->event : 0;
        timer.flag = tk ? &tk->flag : 0;
        timer.ms = timeout_ms < 0 ? INFINITE : (timeout_ms > 0x7FFFFFFE ? 0x7FFFFFFE : (DWORD)timeout_ms);
        timer.stop = CreateEventW(0, TRUE, FALSE, 0);
        if (timer.stop) timer_thread = CreateThread(0, 0, tn_os_timer_thread, &timer, 0, 0);
    }
    tn_os_drain_run(&out);
    TN_GC_BLOCKING(WaitForSingleObject(thread, INFINITE));
    CloseHandle(thread);
    if (timer_thread) {
        SetEvent(timer.stop);
        WaitForSingleObject(timer_thread, INFINITE);
        CloseHandle(timer_thread);
    }
    if (timer.stop) CloseHandle(timer.stop);
    if (watcher) {
        SetEvent(watch.stop);
        WaitForSingleObject(watcher, INFINITE);
        CloseHandle(watcher);
    }
    if (watch.stop) CloseHandle(watch.stop);
    c->captured[0] = out.data;
    c->captured_len[0] = out.len;
    c->captured[1] = err.data;
    c->captured_len[1] = err.len;
    if (out.over) mask |= 1;
    if (err.over) mask |= 2;
    if (timer.fired == 1 && mask == 0) mask |= 4;
    if (timer.fired == 2 && mask == 0) mask |= 8;
    return mask;
}

int64_t tn_os_child_collect_until(int64_t child, uint64_t out_limit, uint64_t err_limit, uint64_t unlimited_mask, int64_t timeout_ms) {
    return tn_os_child_collect_c(child, out_limit, err_limit, unlimited_mask, timeout_ms, 0);
}

int64_t tn_os_child_collect(int64_t child, uint64_t out_limit, uint64_t err_limit, uint64_t unlimited_mask) {
    return tn_os_child_collect_c(child, out_limit, err_limit, unlimited_mask, -1, 0);
}

#elif defined(__unix__) || defined(__APPLE__)

#include <poll.h>
#include <signal.h>
#include <sys/wait.h>
extern char** environ;

typedef struct tn_os_child {
    int pid;
#ifdef __linux__
    int pidfd; /* Opened lazily, borrowed only while the child is owned. */
    unsigned exit_delay_ms;
#endif
    int group; /* the child leads its own process group */
    int pipe[3];
    unsigned char* captured[2];
    size_t captured_len[2];
} tn_os_child;

/* A descriptor moved above the standard streams, close-on-exec. */
static int tn_os_high_fd(int fd) {
    int moved;
    if (fd < 0) return -1;
    moved = fcntl(fd, F_DUPFD_CLOEXEC, 3);
    close(fd);
    return moved;
}

/* The program path: as given when it contains a `/`, otherwise the first executable file found on
   the PATH of `envp`. 0 and `*err` set to an errno on failure. */
static char* tn_os_find_program(const char* name, char** envp, int* err) {
    const char* path = "/usr/bin:/bin";
    size_t nlen = strlen(name);
    int denied = 0;
    size_t i;
    const char* p;
    if (strchr(name, '/')) {
        char* copy = (char*)malloc(nlen + 1);
        if (!copy) { *err = ENOMEM; return 0; }
        memcpy(copy, name, nlen + 1);
        return copy;
    }
    for (i = 0; envp[i]; i++) {
        if (strncmp(envp[i], "PATH=", 5) == 0) { path = envp[i] + 5; break; }
    }
    p = path;
    for (;;) {
        const char* colon = strchr(p, ':');
        size_t dlen = colon ? (size_t)(colon - p) : strlen(p);
        char* candidate = (char*)malloc(dlen + 1 + nlen + 1);
        struct stat st;
        if (!candidate) { *err = ENOMEM; return 0; }
        if (dlen == 0) {
            memcpy(candidate, name, nlen + 1);
        } else {
            memcpy(candidate, p, dlen);
            candidate[dlen] = '/';
            memcpy(candidate + dlen + 1, name, nlen + 1);
        }
        if (stat(candidate, &st) == 0 && S_ISREG(st.st_mode)) {
            if (access(candidate, X_OK) == 0) return candidate;
            denied = 1;
        }
        free(candidate);
        if (!colon) break;
        p = colon + 1;
    }
    *err = denied ? EACCES : ENOENT;
    return 0;
}

int64_t tn_os_process_spawn(uint64_t prog, uint64_t prog_len, uint64_t args, uint64_t args_len,
                    uint64_t env, uint64_t env_len, uint64_t cwd, uint64_t cwd_len, uint64_t flags,
                    int64_t file_in, int64_t file_out, int64_t file_err) {
    const unsigned char* program = (const unsigned char*)(uintptr_t)prog;
    char* name = 0;
    char* wd = 0;
    char* path = 0;
    char** argv = 0;
    char** envp = 0;
    size_t argc = 0, envc = 0, parent_envc = 0, i;
    int child_end[3] = {-1, -1, -1};
    int parent_end[3] = {-1, -1, -1};
    int close_it[3] = {0, 0, 0};
    int errpipe[2] = {-1, -1};
    tn_os_child* child = 0;
    int64_t result = 0;
    int stream, pid, err = 0;
    ssize_t got;
    tn_os_ok();
    if (prog_len == 0 || tn_os_has_nul(program, (size_t)prog_len)) return tn_os_err(TN_OSK_INVALID_PATH, 0);
    name = (char*)malloc((size_t)prog_len + 1);
    if (!name) return tn_os_err(TN_OSK_OTHER, ENOMEM);
    memcpy(name, program, (size_t)prog_len);
    name[prog_len] = 0;
    {
        const unsigned char* at = (const unsigned char*)(uintptr_t)args;
        const unsigned char* end = at + args_len;
        const unsigned char* bytes;
        size_t n;
        size_t count = 0;
        const unsigned char* probe = at;
        while (tn_os_pack_next(&probe, end, &bytes, &n)) count++;
        argv = (char**)calloc(count + 2, sizeof(char*));
        if (!argv) { result = tn_os_err(TN_OSK_OTHER, ENOMEM); goto done; }
        argv[argc++] = name;
        while (tn_os_pack_next(&at, end, &bytes, &n)) {
            char* a;
            if (tn_os_has_nul(bytes, n)) { result = tn_os_err(TN_OSK_INVALID_PATH, 0); goto done; }
            a = (char*)malloc(n + 1);
            if (!a) { result = tn_os_err(TN_OSK_OTHER, ENOMEM); goto done; }
            memcpy(a, bytes, n);
            a[n] = 0;
            argv[argc++] = a;
        }
    }
    if (cwd_len > 0) {
        if (tn_os_has_nul((const unsigned char*)(uintptr_t)cwd, (size_t)cwd_len)) { result = tn_os_err(TN_OSK_INVALID_PATH, 0); goto done; }
        wd = (char*)malloc((size_t)cwd_len + 1);
        if (!wd) { result = tn_os_err(TN_OSK_OTHER, ENOMEM); goto done; }
        memcpy(wd, (const void*)(uintptr_t)cwd, (size_t)cwd_len);
        wd[cwd_len] = 0;
    }
    /* The environment: the parent's (unless cleared) with the overrides applied. */
    if (!(flags & TN_OSP_ENV_CLEAR)) {
        while (environ && environ[parent_envc]) parent_envc++;
    }
    {
        size_t cap = parent_envc + 1;
        const unsigned char* at = (const unsigned char*)(uintptr_t)env;
        const unsigned char* end = at + env_len;
        const unsigned char *nm, *vl;
        size_t nn, vn;
        int unset;
        const unsigned char* probe = at;
        while (tn_os_env_next(&probe, end, &nm, &nn, &vl, &vn, &unset)) cap++;
        envp = (char**)calloc(cap + 1, sizeof(char*));
        if (!envp) { result = tn_os_err(TN_OSK_OTHER, ENOMEM); goto done; }
        for (i = 0; i < parent_envc; i++) {
            size_t n = strlen(environ[i]);
            envp[envc] = (char*)malloc(n + 1);
            if (!envp[envc]) { result = tn_os_err(TN_OSK_OTHER, ENOMEM); goto done; }
            memcpy(envp[envc], environ[i], n + 1);
            envc++;
        }
        while (tn_os_env_next(&at, end, &nm, &nn, &vl, &vn, &unset)) {
            char* entry;
            size_t k;
            if (nn == 0 || tn_os_has_nul(nm, nn) || tn_os_has_nul(vl, vn) || memchr(nm, '=', nn)) {
                result = tn_os_err(TN_OSK_INVALID_PATH, 0);
                goto done;
            }
            if (unset) {
                for (k = 0; k < envc; k++) {
                    if (strncmp(envp[k], (const char*)nm, nn) == 0 && envp[k][nn] == '=') {
                        free(envp[k]);
                        memmove(envp + k, envp + k + 1, (envc - k - 1) * sizeof(char*));
                        /* execve and the PATH lookup need the new terminator,
                           even when the removed entry was the last one. */
                        envp[--envc] = NULL;
                        break;
                    }
                }
                continue;
            }
            entry = (char*)malloc(nn + 1 + vn + 1);
            if (!entry) { result = tn_os_err(TN_OSK_OTHER, ENOMEM); goto done; }
            memcpy(entry, nm, nn);
            entry[nn] = '=';
            memcpy(entry + nn + 1, vl, vn);
            entry[nn + 1 + vn] = 0;
            for (k = 0; k < envc; k++) {
                if (strncmp(envp[k], entry, nn + 1) == 0) break;
            }
            if (k < envc) {
                free(envp[k]);
                envp[k] = entry;
            } else {
                envp[envc++] = entry;
            }
        }
    }
    path = tn_os_find_program(name, envp, &err);
    if (!path) { result = tn_os_err(tn_os_kind_errno(err), (int32_t)err); goto done; }
    for (stream = 0; stream < 3; stream++) {
        unsigned mode = (unsigned)((flags >> (stream * 2)) & 3);
        int64_t file = stream == 0 ? file_in : stream == 1 ? file_out : file_err;
        if (file >= 0) {
            /* A file-backed stream: the child gets a duplicate of the descriptor (the parent's `File`
               stays open), sharing the open file description and so its offset. */
            child_end[stream] = fcntl((int)file, F_DUPFD_CLOEXEC, 3);
            if (child_end[stream] < 0) { result = tn_os_errno(); goto done; }
        } else if (mode == TN_OSP_PIPE) {
            int fds[2];
            if (tn_os_private_pipe(fds) != 0) { result = tn_os_errno(); goto done; }
            fds[0] = tn_os_high_fd(fds[0]);
            fds[1] = tn_os_high_fd(fds[1]);
            if (fds[0] < 0 || fds[1] < 0) {
                if (fds[0] >= 0) close(fds[0]);
                if (fds[1] >= 0) close(fds[1]);
                result = tn_os_errno();
                goto done;
            }
            child_end[stream] = stream == 0 ? fds[0] : fds[1];
            parent_end[stream] = stream == 0 ? fds[1] : fds[0];
        } else if (mode == TN_OSP_CLOSE) {
            close_it[stream] = 1;
        } else if (mode == TN_OSP_DISCARD) {
            child_end[stream] = tn_os_high_fd(open("/dev/null", O_RDWR | O_CLOEXEC));
            if (child_end[stream] < 0) { result = tn_os_errno(); goto done; }
        }
    }
    if (tn_os_private_pipe(errpipe) != 0) { result = tn_os_errno(); goto done; }
    errpipe[0] = tn_os_high_fd(errpipe[0]);
    if (errpipe[0] < 0) { result = tn_os_errno(); goto done; }
    errpipe[1] = tn_os_high_fd(errpipe[1]);
    if (errpipe[1] < 0) { result = tn_os_errno(); goto done; }
    {
        /* Writing to a child that has gone is an `EPIPE` error, not a fatal signal. */
        struct sigaction ignore;
        memset(&ignore, 0, sizeof(ignore));
        ignore.sa_handler = SIG_IGN;
        sigaction(SIGPIPE, &ignore, 0);
    }
    pid = fork();
    if (pid < 0) { result = tn_os_errno(); goto done; }
    if (pid == 0) {
        /* Only async-signal-safe calls from here to `execve`. */
        struct sigaction dfl;
        int fd;
        int e;
        memset(&dfl, 0, sizeof(dfl));
        dfl.sa_handler = SIG_DFL;
        sigaction(SIGPIPE, &dfl, 0);
        if (flags & TN_OSP_GROUP) setpgid(0, 0);
        for (fd = 0; fd < 3; fd++) {
            if (close_it[fd]) close(fd);
            else if (child_end[fd] >= 0 && dup2(child_end[fd], fd) < 0) { e = errno; (void)!write(errpipe[1], &e, sizeof(e)); _exit(127); }
        }
        if (wd && chdir(wd) != 0) { e = errno; (void)!write(errpipe[1], &e, sizeof(e)); _exit(127); }
        execve(path, argv, envp);
        e = errno;
        (void)!write(errpipe[1], &e, sizeof(e));
        _exit(127);
    }
    close(errpipe[1]);
    errpipe[1] = -1;
    /* The same call in the parent closes the race with the child's own (the first one wins). */
    if (flags & TN_OSP_GROUP) setpgid(pid, pid);
    for (;;) {
        int e = 0;
        TN_GC_BLOCKING(got = read(errpipe[0], &e, sizeof(e)));
        if (got < 0 && errno == EINTR) continue;
        if (got == (ssize_t)sizeof(e)) {
            int status;
            /* The exec failed: reap the child that never ran. */
            while (waitpid(pid, &status, 0) < 0 && errno == EINTR) { }
            result = tn_os_err(tn_os_kind_errno(e), (int32_t)e);
            goto done;
        }
        break;
    }
    child = (tn_os_child*)calloc(1, sizeof(tn_os_child));
    if (!child) {
        int status;
        kill(pid, SIGKILL);
        while (waitpid(pid, &status, 0) < 0 && errno == EINTR) { }
        result = tn_os_err(TN_OSK_OTHER, ENOMEM);
        goto done;
    }
#ifdef __linux__
    child->pidfd = -1;
#endif
    child->pid = pid;
    child->group = (flags & TN_OSP_GROUP) != 0;
    for (stream = 0; stream < 3; stream++) {
        child->pipe[stream] = parent_end[stream];
        parent_end[stream] = -1;
    }
    result = (int64_t)(intptr_t)child;
done:
    for (stream = 0; stream < 3; stream++) {
        if (child_end[stream] >= 0) close(child_end[stream]);
        if (parent_end[stream] >= 0) close(parent_end[stream]);
    }
    if (errpipe[0] >= 0) close(errpipe[0]);
    if (errpipe[1] >= 0) close(errpipe[1]);
    if (argv) {
        for (i = 1; i < argc; i++) free(argv[i]);
        free(argv);
    }
    if (envp) {
        for (i = 0; i < envc; i++) free(envp[i]);
        free(envp);
    }
    free(name);
    free(wd);
    free(path);
    return result;
}

static void tn_os_child_free(tn_os_child* c) {
    int i;
    for (i = 0; i < 3; i++) {
        if (c->pipe[i] >= 0) close(c->pipe[i]);
    }
#ifdef __linux__
    if (c->pidfd >= 0) close(c->pidfd);
#endif
    free(c->captured[0]);
    free(c->captured[1]);
    free(c);
}

int64_t tn_os_child_id(int64_t child) { return (int64_t)((tn_os_child*)(intptr_t)child)->pid; }

int64_t tn_os_child_read(int64_t child, uint64_t which, uint64_t dest, uint64_t cap) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    ssize_t got = -1;
    tn_os_ok();
    if (which < 1 || which > 2 || c->pipe[which] < 0) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    if (cap == 0) return 0;
    for (;;) {
        TN_GC_BLOCKING(got = read(c->pipe[which], (void*)(uintptr_t)dest, (size_t)cap));
        if (got >= 0 || errno != EINTR) break;
    }
    if (got < 0) return tn_os_errno();
    return (int64_t)got;
}

int64_t tn_os_child_write(int64_t child, uint64_t src, uint64_t len) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    ssize_t put = -1;
    tn_os_ok();
    if (c->pipe[0] < 0) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    if (len == 0) return 0;
    for (;;) {
        TN_GC_BLOCKING(put = write(c->pipe[0], (const void*)(uintptr_t)src, (size_t)len));
        if (put >= 0 || errno != EINTR) break;
    }
    if (put < 0) return tn_os_errno();
    return (int64_t)put;
}

int64_t tn_os_child_close_stdin(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_os_ok();
    if (c->pipe[0] >= 0) {
        close(c->pipe[0]);
        c->pipe[0] = -1;
    }
    return 0;
}

static int64_t tn_os_child_reap(tn_os_child* c) {
    int status = 0;
    pid_t r = -1;
    for (;;) {
        TN_GC_BLOCKING(r = waitpid(c->pid, &status, 0));
        if (r >= 0 || errno != EINTR) break;
    }
    if (r < 0) return tn_os_errno();
    if (WIFEXITED(status)) return (int64_t)WEXITSTATUS(status);
    if (WIFSIGNALED(status)) return ((int64_t)1 << 32) | (int64_t)WTERMSIG(status);
    return 0;
}

/* True when the direct child has ended, without reaping it. */
static int tn_os_child_ended(const tn_os_child* c) {
    siginfo_t info;
    memset(&info, 0, sizeof(info));
    return waitid(P_PID, (id_t)c->pid, &info, WEXITED | WNOHANG | WNOWAIT) == 0 && info.si_pid == c->pid;
}

/* Waits up to `timeout_ms` (a negative value is no limit) for the child to end, without reaping it or
   releasing its record: 1 when it has ended, 0 when it is still running, a negative error otherwise. */
int64_t tn_os_child_poll_c(int64_t child, int64_t timeout_ms, int64_t token) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    int64_t start = tn_clock_monotonic_ns();
    int64_t step = 1;
    tn_os_ok();
    for (;;) {
        siginfo_t info;
        int64_t left;
        memset(&info, 0, sizeof(info));
        if (waitid(P_PID, (id_t)c->pid, &info, WEXITED | WNOHANG | WNOWAIT) != 0) {
            if (errno == EINTR) continue;
            return tn_os_errno();
        }
        if (info.si_pid == c->pid) return 1;
        if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) return 2;
        if (timeout_ms == 0) return 0;
        left = timeout_ms < 0 ? step : timeout_ms - (tn_clock_monotonic_ns() - start) / 1000000;
        if (left <= 0) return 0;
        if (left > step) left = step;
        if (t && t->fds[0] >= 0) {
            struct pollfd wake;
            wake.fd = t->fds[0];
            wake.events = POLLIN;
            wake.revents = 0;
            TN_GC_BLOCKING(poll(&wake, 1, (int)left));
        } else {
            TN_GC_BLOCKING(poll(0, 0, (int)left));
        }
        if (step < 5) step++;
    }
}

int64_t tn_os_child_poll(int64_t child, int64_t timeout_ms) {
    return tn_os_child_poll_c(child, timeout_ms, 0);
}

/* Pipes (Phase 51 section 2.34). An end is a close-on-exec descriptor at 3 or above. A timed read waits with `poll`
   on the end and the token's descriptor; a timed write waits for `POLLOUT` and writes at most `PIPE_BUF` bytes, so
   the end never needs `O_NONBLOCK`, which a child that inherits it would share. */
int64_t tn_os_pipe_create(uint64_t dest) {
    int raw[2];
    int r;
    int w;
    struct sigaction ignore;
    tn_os_ok();
    /* Writing to a pipe whose reader has gone is an `EPIPE` error, not a fatal signal. */
    memset(&ignore, 0, sizeof(ignore));
    ignore.sa_handler = SIG_IGN;
    sigaction(SIGPIPE, &ignore, 0);
    if (tn_os_private_pipe(raw) != 0) return tn_os_errno();
    r = tn_os_high_fd(raw[0]);
    w = tn_os_high_fd(raw[1]);
    if (r < 0 || w < 0) {
        int e = errno;
        if (r >= 0) close(r);
        if (w >= 0) close(w);
        errno = e;
        return tn_os_errno();
    }
    ((int64_t*)(uintptr_t)dest)[0] = (int64_t)r;
    ((int64_t*)(uintptr_t)dest)[1] = (int64_t)w;
    return 0;
}

int64_t tn_os_pipe_close(int64_t h) {
    tn_os_ok();
    if (close((int)h) != 0 && errno != EINTR) return tn_os_errno();
    return 0;
}

int64_t tn_os_pipe_read(int64_t h, uint64_t dest, uint64_t cap, int64_t timeout_ms, int64_t token) {
    int fd = (int)h;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    int64_t start;
    tn_os_ok();
    if (cap == 0) return 0;
    if (timeout_ms < 0 && !t) {
        ssize_t got = -1;
        for (;;) {
            TN_GC_BLOCKING(got = read(fd, (void*)(uintptr_t)dest, (size_t)cap));
            if (got >= 0 || errno != EINTR) break;
        }
        if (got < 0) return tn_os_errno();
        return (int64_t)got;
    }
    start = tn_clock_monotonic_ns();
    for (;;) {
        struct pollfd fds[2];
        nfds_t n = 1;
        int64_t left = -1;
        int span;
        int pr = 0;
        fds[0].fd = fd;
        fds[0].events = POLLIN;
        fds[0].revents = 0;
        if (t && t->fds[0] >= 0) {
            fds[1].fd = t->fds[0];
            fds[1].events = POLLIN;
            fds[1].revents = 0;
            n = 2;
        }
        if (timeout_ms >= 0) {
            left = timeout_ms - (tn_clock_monotonic_ns() - start) / 1000000;
            if (left < 0) left = 0;
        }
        span = left < 0 || left > 2147483646 ? (left < 0 ? -1 : 2147483646) : (int)left;
        /* A polled token is read in 20 ms slices. */
        if (t && n == 1 && (span < 0 || span > 20)) span = 20;
        TN_GC_BLOCKING(pr = poll(fds, n, span));
        if (pr < 0) {
            if (errno == EINTR) continue;
            return tn_os_errno();
        }
        if (fds[0].revents & (POLLIN | POLLHUP | POLLERR | POLLNVAL)) {
            /* Data (or the end of the stream) wins over an expired deadline and a set token. */
            ssize_t got = read(fd, (void*)(uintptr_t)dest, (size_t)cap);
            if (got < 0) {
                if (errno == EINTR || errno == EAGAIN) continue;
                return tn_os_errno();
            }
            return (int64_t)got;
        }
        if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) return TN_OS_PIPE_CANCELLED;
        if (timeout_ms >= 0 && tn_clock_monotonic_ns() - start >= timeout_ms * 1000000) return TN_OS_PIPE_TIMED_OUT;
    }
}

int64_t tn_os_pipe_write(int64_t h, uint64_t src, uint64_t len, int64_t timeout_ms, int64_t token) {
    int fd = (int)h;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    int64_t start;
    tn_os_ok();
    if (len == 0) return 0;
    if (timeout_ms < 0 && !t) {
        ssize_t put = -1;
        for (;;) {
            TN_GC_BLOCKING(put = write(fd, (const void*)(uintptr_t)src, (size_t)len));
            if (put >= 0 || errno != EINTR) break;
        }
        if (put < 0) return tn_os_errno();
        return (int64_t)put;
    }
    start = tn_clock_monotonic_ns();
    for (;;) {
        struct pollfd fds[2];
        nfds_t n = 1;
        int64_t left = -1;
        int span;
        int pr = 0;
        fds[0].fd = fd;
        fds[0].events = POLLOUT;
        fds[0].revents = 0;
        if (t && t->fds[0] >= 0) {
            fds[1].fd = t->fds[0];
            fds[1].events = POLLIN;
            fds[1].revents = 0;
            n = 2;
        }
        if (timeout_ms >= 0) {
            left = timeout_ms - (tn_clock_monotonic_ns() - start) / 1000000;
            if (left < 0) left = 0;
        }
        span = left < 0 || left > 2147483646 ? (left < 0 ? -1 : 2147483646) : (int)left;
        if (t && n == 1 && (span < 0 || span > 20)) span = 20;
        TN_GC_BLOCKING(pr = poll(fds, n, span));
        if (pr < 0) {
            if (errno == EINTR) continue;
            return tn_os_errno();
        }
        if (fds[0].revents & (POLLOUT | POLLHUP | POLLERR | POLLNVAL)) {
            size_t chunk = len < 4096 ? (size_t)len : 4096;
            ssize_t put = write(fd, (const void*)(uintptr_t)src, chunk);
            if (put < 0) {
                if (errno == EINTR || errno == EAGAIN) continue;
                return tn_os_errno();
            }
            return (int64_t)put;
        }
        if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) return TN_OS_PIPE_CANCELLED;
        if (timeout_ms >= 0 && tn_clock_monotonic_ns() - start >= timeout_ms * 1000000) return TN_OS_PIPE_TIMED_OUT;
    }
}

int64_t tn_os_child_wait(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    int64_t result;
    tn_os_ok();
    tn_os_child_close_stdin(child);
    result = tn_os_child_reap(c);
    /* A managed group is torn down once the direct child is reaped. */
    if (c->group) kill(-c->pid, SIGKILL);
    tn_os_child_free(c);
    return result;
}

int64_t tn_os_child_kill(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    int64_t result;
    tn_os_ok();
    kill(c->group ? -c->pid : c->pid, SIGKILL);
    result = tn_os_child_reap(c);
    tn_os_child_free(c);
    return result;
}

int64_t tn_os_child_detach(int64_t child) {
    tn_os_ok();
    tn_os_child_free((tn_os_child*)(intptr_t)child);
    return 0;
}

/* Ends the child without waiting for it or releasing its record (`RunningChild.stop`). */
int64_t tn_os_child_terminate(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_os_ok();
    kill(c->group ? -c->pid : c->pid, SIGKILL);
    return 0;
}

/* Asks the child to end with `SIGTERM` (its whole group under `ManagedGroup`). The child may handle,
   delay or ignore it; the caller waits and escalates to `force_stop`. */
int64_t tn_os_child_request_stop(int64_t child) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_os_ok();
    if (kill(c->group ? -c->pid : c->pid, SIGTERM) != 0) return tn_os_errno();
    return 0;
}

typedef struct {
    int fd;
    unsigned char* data;
    size_t len, cap;
    uint64_t limit;
    int unlimited;
    int over;
} tn_os_drain;

static int tn_os_drain_take(tn_os_drain* d, const unsigned char* buf, size_t got) {
    size_t take = got;
    if (d->over) return 0;
    if (!d->unlimited && (uint64_t)d->len + take > d->limit) {
        take = (size_t)(d->limit - (uint64_t)d->len);
        d->over = 1;
    }
    if (take > 0) {
        if (d->len + take > d->cap) {
            size_t cap = d->cap ? d->cap : 4096;
            unsigned char* grown;
            while (cap < d->len + take) cap *= 2;
            grown = (unsigned char*)realloc(d->data, cap);
            if (!grown) { d->over = 1; return 1; }
            d->data = grown;
            d->cap = cap;
        }
        memcpy(d->data + d->len, buf, take);
        d->len += take;
    }
    return d->over;
}

/* Drains the child's piped stdout and stderr concurrently into bounded buffers with `poll`. Answers
   a mask of the streams that exceeded their limit (1 stdout, 2 stderr); the child is killed when one
   did, and the rest of both pipes is read and dropped. */
int64_t tn_os_child_collect_c(int64_t child, uint64_t out_limit, uint64_t err_limit, uint64_t unlimited_mask, int64_t timeout_ms, int64_t token) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    tn_os_drain d[2];
    int open_count = 2;
    int killed = 0;
    int timed_out = 0;
    int cancelled = 0;
    int64_t start = tn_clock_monotonic_ns();
    int64_t mask = 0;
    int i;
    tn_os_ok();
    if (c->pipe[1] < 0 || c->pipe[2] < 0) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    memset(d, 0, sizeof(d));
    d[0].fd = c->pipe[1];
    d[0].limit = out_limit;
    d[0].unlimited = (unlimited_mask & 1) != 0;
    d[1].fd = c->pipe[2];
    d[1].limit = err_limit;
    d[1].unlimited = (unlimited_mask & 2) != 0;
    while (open_count > 0) {
        struct pollfd fds[3];
        int nfds = 2;
        int ready = -1;
        int wait_ms = c->group ? 50 : -1;
        for (i = 0; i < 2; i++) {
            fds[i].fd = d[i].fd;
            fds[i].events = POLLIN;
            fds[i].revents = 0;
        }
        if (t && !killed) {
            if (__atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) {
                /* The token is set: a child that has already ended is not a cancellation. */
                if (!tn_os_child_ended(c)) {
                    kill(c->group ? -c->pid : c->pid, SIGKILL);
                    killed = 1;
                    cancelled = 1;
                }
                t = 0;
            } else if (t->fds[0] >= 0) {
                fds[2].fd = t->fds[0];
                fds[2].events = POLLIN;
                fds[2].revents = 0;
                nfds = 3;
            } else if (wait_ms < 0 || wait_ms > 50) {
                wait_ms = 50;
            }
        }
        if (timeout_ms >= 0 && !killed) {
            int64_t left = timeout_ms - (tn_clock_monotonic_ns() - start) / 1000000;
            if (left <= 0) {
                /* The deadline: a child that has already ended is not a timeout. */
                if (!tn_os_child_ended(c)) {
                    kill(c->group ? -c->pid : c->pid, SIGKILL);
                    killed = 1;
                    timed_out = 1;
                }
                timeout_ms = -1;
            } else if (wait_ms < 0 || left < wait_ms) {
                wait_ms = (int)(left > 50 ? 50 : left);
            }
        }
        TN_GC_BLOCKING(ready = poll(fds, nfds, wait_ms));
        if (ready < 0) {
            if (errno == EINTR) continue;
            return tn_os_errno();
        }
        if (c->group && !killed) {
            /* A managed group: when the direct child has ended, end the group so a descendant that
               holds a captured stream open cannot keep this call waiting. */
            siginfo_t info;
            memset(&info, 0, sizeof(info));
            if (waitid(P_PID, (id_t)c->pid, &info, WEXITED | WNOHANG | WNOWAIT) == 0 && info.si_pid == c->pid) {
                kill(-c->pid, SIGKILL);
                killed = 1;
            }
        }
        for (i = 0; i < 2; i++) {
            unsigned char buf[4096];
            ssize_t got;
            if (d[i].fd < 0 || !(fds[i].revents & (POLLIN | POLLHUP | POLLERR))) continue;
            TN_GC_BLOCKING(got = read(d[i].fd, buf, sizeof(buf)));
            if (got < 0 && errno == EINTR) continue;
            if (got <= 0) {
                d[i].fd = -1;
                open_count--;
                continue;
            }
            if (tn_os_drain_take(&d[i], buf, (size_t)got) && !killed) {
                kill(c->group ? -c->pid : c->pid, SIGKILL);
                killed = 1;
            }
        }
    }
    c->captured[0] = d[0].data;
    c->captured_len[0] = d[0].len;
    c->captured[1] = d[1].data;
    c->captured_len[1] = d[1].len;
    if (d[0].over) mask |= 1;
    if (d[1].over) mask |= 2;
    if (timed_out && mask == 0) mask |= 4;
    if (cancelled && mask == 0) mask |= 8;
    return mask;
}

int64_t tn_os_child_collect_until(int64_t child, uint64_t out_limit, uint64_t err_limit, uint64_t unlimited_mask, int64_t timeout_ms) {
    return tn_os_child_collect_c(child, out_limit, err_limit, unlimited_mask, timeout_ms, 0);
}

int64_t tn_os_child_collect(int64_t child, uint64_t out_limit, uint64_t err_limit, uint64_t unlimited_mask) {
    return tn_os_child_collect_c(child, out_limit, err_limit, unlimited_mask, -1, 0);
}

#else

int64_t tn_os_process_spawn(uint64_t prog, uint64_t prog_len, uint64_t args, uint64_t args_len,
                    uint64_t env, uint64_t env_len, uint64_t cwd, uint64_t cwd_len, uint64_t flags,
                    int64_t file_in, int64_t file_out, int64_t file_err) {
    (void)prog; (void)prog_len; (void)args; (void)args_len; (void)env; (void)env_len;
    (void)cwd; (void)cwd_len; (void)flags; (void)file_in; (void)file_out; (void)file_err;
    tn_os_ok();
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_child_id(int64_t child) { (void)child; return 0; }
int64_t tn_os_child_read(int64_t child, uint64_t which, uint64_t dest, uint64_t cap) {
    (void)child; (void)which; (void)dest; (void)cap;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_child_write(int64_t child, uint64_t src, uint64_t len) {
    (void)child; (void)src; (void)len;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_child_close_stdin(int64_t child) { (void)child; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_pipe_create(uint64_t dest) { (void)dest; tn_os_ok(); return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_pipe_close(int64_t h) { (void)h; tn_os_ok(); return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_pipe_read(int64_t h, uint64_t dest, uint64_t cap, int64_t timeout_ms, int64_t token) {
    (void)h; (void)dest; (void)cap; (void)timeout_ms; (void)token;
    tn_os_ok();
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_pipe_write(int64_t h, uint64_t src, uint64_t len, int64_t timeout_ms, int64_t token) {
    (void)h; (void)src; (void)len; (void)timeout_ms; (void)token;
    tn_os_ok();
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_child_wait(int64_t child) { (void)child; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_child_kill(int64_t child) { (void)child; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_child_detach(int64_t child) { (void)child; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_child_terminate(int64_t child) { (void)child; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_child_request_stop(int64_t child) { (void)child; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_child_collect(int64_t child, uint64_t out_limit, uint64_t err_limit, uint64_t unlimited_mask) {
    (void)child; (void)out_limit; (void)err_limit; (void)unlimited_mask;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_child_poll(int64_t child, int64_t timeout_ms) { (void)child; (void)timeout_ms; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_child_poll_c(int64_t child, int64_t timeout_ms, int64_t token) { (void)child; (void)timeout_ms; (void)token; return tn_os_err(TN_OSK_UNSUPPORTED, 0); }
int64_t tn_os_child_collect_c(int64_t child, uint64_t out_limit, uint64_t err_limit, uint64_t unlimited_mask, int64_t timeout_ms, int64_t token) {
    (void)child; (void)out_limit; (void)err_limit; (void)unlimited_mask; (void)timeout_ms; (void)token;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_child_collect_until(int64_t child, uint64_t out_limit, uint64_t err_limit, uint64_t unlimited_mask, int64_t timeout_ms) {
    (void)child; (void)out_limit; (void)err_limit; (void)unlimited_mask; (void)timeout_ms;
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}

#endif

#if defined(_WIN32) || defined(__unix__) || defined(__APPLE__)
/* The bytes `collect` captured for stream 1 (stdout) or 2 (stderr): the count, then a copy. */
int64_t tn_os_child_captured_len(int64_t child, uint64_t which) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    if (which < 1 || which > 2) return 0;
    return (int64_t)c->captured_len[which - 1];
}
int64_t tn_os_child_captured_copy(int64_t child, uint64_t which, uint64_t dest, uint64_t cap) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    size_t n;
    if (which < 1 || which > 2) return 0;
    n = c->captured_len[which - 1];
    if (n > cap) n = (size_t)cap;
    if (n > 0) memcpy((void*)(uintptr_t)dest, c->captured[which - 1], n);
    return (int64_t)n;
}
#else
int64_t tn_os_child_captured_len(int64_t child, uint64_t which) { (void)child; (void)which; return 0; }
int64_t tn_os_child_captured_copy(int64_t child, uint64_t which, uint64_t dest, uint64_t cap) {
    (void)child; (void)which; (void)dest; (void)cap;
    return 0;
}
#endif

/* Signals (Phase 51 section 2.35). A watcher is a slot in a fixed table of 64 that the process-wide handler reads
   without a lock: the handler only sets a pending bit per kind (1 Interrupt, 2 Terminate, 3 Hangup) and wakes the
   watcher (one byte on a non-blocking pipe on POSIX, an event on Windows), or signals the watcher's cancellation
   token for `cancel_on`. Slots are edited under a lock outside the handler; a closing watcher waits until no handler
   is running before it frees the slot. The handler is installed for a kind when its first watcher appears and the
   previous disposition is restored when the last one goes. */
#if defined(_WIN32) || defined(__unix__) || defined(__APPLE__)
typedef struct tn_sig_watcher {
    uint32_t mask;
    uint32_t pending;
    int64_t token;
#if defined(_WIN32)
    HANDLE event;
#else
    int fds[2];
#endif
} tn_sig_watcher;

#define TN_SIG_SLOTS 64
static tn_sig_watcher* tn_sig_slots[TN_SIG_SLOTS];
static atomic_flag tn_sig_lock = ATOMIC_FLAG_INIT;
static int tn_sig_count[4];
static int32_t tn_sig_active;

static void tn_sig_wake(tn_sig_watcher* w) {
#if defined(_WIN32)
    if (w->event) SetEvent(w->event);
#else
    if (w->fds[1] >= 0) {
        char one = 1;
        ssize_t ignored = write(w->fds[1], &one, 1);
        (void)ignored;
    }
#endif
}

/* Async-signal-safe: atomics, `write`/`SetEvent` and `tn_cancel_signal` only. Returns whether a watcher took it. */
static int tn_sig_deliver(int kind) {
    uint32_t bit = 1u << kind;
    int taken = 0;
    int i;
    __atomic_add_fetch(&tn_sig_active, 1, __ATOMIC_SEQ_CST);
    for (i = 0; i < TN_SIG_SLOTS; i++) {
        tn_sig_watcher* w = __atomic_load_n(&tn_sig_slots[i], __ATOMIC_ACQUIRE);
        if (!w || !(w->mask & bit)) continue;
        taken = 1;
        __atomic_fetch_or(&w->pending, bit, __ATOMIC_SEQ_CST);
        if (w->token) tn_cancel_signal(w->token);
        else tn_sig_wake(w);
    }
    __atomic_sub_fetch(&tn_sig_active, 1, __ATOMIC_SEQ_CST);
    return taken;
}

/* The lowest pending kind, cleared; 0 when none is pending. */
static int tn_sig_take(tn_sig_watcher* w) {
    uint32_t p = __atomic_load_n(&w->pending, __ATOMIC_ACQUIRE);
    while (p) {
        int kind = 1;
        while (!(p & (1u << kind))) kind++;
        if (__atomic_compare_exchange_n(&w->pending, &p, p & ~(1u << kind), 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE))
            return kind;
    }
    return 0;
}

static void tn_sig_free(tn_sig_watcher* w) {
    if (w->token) tn_cancel_release(w->token);
#if defined(_WIN32)
    if (w->event) CloseHandle(w->event);
#else
    if (w->fds[0] >= 0) close(w->fds[0]);
    if (w->fds[1] >= 0) close(w->fds[1]);
#endif
    free(w);
}
#endif

#if defined(_WIN32)

static int tn_sig_ctrl_kind(DWORD type) {
    switch (type) {
    case CTRL_C_EVENT: return 1;
    case CTRL_BREAK_EVENT:
    case CTRL_CLOSE_EVENT:
    case CTRL_LOGOFF_EVENT:
    case CTRL_SHUTDOWN_EVENT: return 2;
    default: return 0;
    }
}

static BOOL WINAPI tn_sig_ctrl_handler(DWORD type) {
    int kind = tn_sig_ctrl_kind(type);
    if (!kind) return FALSE;
    /* A kind no watcher waits for goes on to the next handler (the default ends the process). */
    return tn_sig_deliver(kind) ? TRUE : FALSE;
}

static int64_t tn_sig_install(uint32_t mask, int64_t take_over, int* installed) {
    int total = tn_sig_count[1] + tn_sig_count[2] + tn_sig_count[3];
    int k;
    (void)take_over;
    if (mask & (1u << 3)) return tn_os_err(TN_OSK_UNSUPPORTED, 0);
    if (total == 0 && !SetConsoleCtrlHandler(tn_sig_ctrl_handler, TRUE)) return tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError());
    for (k = 1; k <= 3; k++) if (mask & (1u << k)) { tn_sig_count[k]++; installed[k] = 1; }
    return 0;
}

static void tn_sig_uninstall(uint32_t mask) {
    int k;
    for (k = 1; k <= 3; k++) if (mask & (1u << k)) tn_sig_count[k]--;
    if (tn_sig_count[1] + tn_sig_count[2] + tn_sig_count[3] == 0) SetConsoleCtrlHandler(tn_sig_ctrl_handler, FALSE);
}

#elif defined(__unix__) || defined(__APPLE__)

static struct sigaction tn_sig_previous[4];

static int tn_sig_number(int kind) {
    return kind == 1 ? SIGINT : kind == 2 ? SIGTERM : SIGHUP;
}

static void tn_sig_posix_handler(int sig) {
    int saved = errno;
    tn_sig_deliver(sig == SIGINT ? 1 : sig == SIGTERM ? 2 : 3);
    errno = saved;
}

static void tn_sig_uninstall(uint32_t mask) {
    int k;
    for (k = 1; k <= 3; k++) {
        if (!(mask & (1u << k))) continue;
        if (--tn_sig_count[k] == 0) sigaction(tn_sig_number(k), &tn_sig_previous[k], 0);
    }
}

static int64_t tn_sig_install(uint32_t mask, int64_t take_over, int* installed) {
    int k;
    for (k = 1; k <= 3; k++) {
        struct sigaction act;
        uint32_t done = 0;
        if (!(mask & (1u << k))) continue;
        if (tn_sig_count[k] == 0) {
            struct sigaction old;
            memset(&act, 0, sizeof(act));
            act.sa_handler = tn_sig_posix_handler;
            act.sa_flags = SA_RESTART;
            if (sigaction(tn_sig_number(k), 0, &old) != 0) goto failed;
            /* A disposition someone else chose (a handler, or `SIG_IGN` as `nohup` leaves `SIGHUP`) is not replaced
               silently. */
            if (old.sa_handler != SIG_DFL && !take_over) {
                int j;
                for (j = 1; j < k; j++) if (installed[j]) done |= 1u << j;
                tn_sig_uninstall(done);
                for (j = 1; j < k; j++) installed[j] = 0;
                return tn_os_err(TN_OSK_UNSUPPORTED, 0);
            }
            if (sigaction(tn_sig_number(k), &act, &tn_sig_previous[k]) != 0) goto failed;
        }
        tn_sig_count[k]++;
        installed[k] = 1;
        continue;
    failed:
        {
            int64_t e = tn_os_errno();
            int j;
            for (j = 1; j < k; j++) if (installed[j]) done |= 1u << j;
            tn_sig_uninstall(done);
            for (j = 1; j < k; j++) installed[j] = 0;
            return e;
        }
    }
    return 0;
}

#endif

#if defined(_WIN32) || defined(__unix__) || defined(__APPLE__)

/* A watcher of the kinds in `mask` (bits 1..3), or with a `token` the registration of `cancel_on`. */
int64_t tn_os_signal_watch(uint64_t mask, int64_t take_over, int64_t token) {
    tn_sig_watcher* w;
    int installed[4] = {0, 0, 0, 0};
    int slot = -1;
    int i;
    int64_t r;
    tn_os_ok();
    mask &= 0xE;
    if (mask == 0) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    w = (tn_sig_watcher*)calloc(1, sizeof(tn_sig_watcher));
    if (!w) return tn_os_err(TN_OSK_OTHER, 0);
    w->mask = (uint32_t)mask;
#if defined(_WIN32)
    if (!token) {
        w->event = CreateEventW(0, FALSE, FALSE, 0);
        if (!w->event) { free(w); return tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError()); }
    }
#else
    w->fds[0] = -1;
    w->fds[1] = -1;
    if (!token) {
        int raw[2];
        if (tn_os_private_pipe(raw) != 0) { int64_t e = tn_os_errno(); free(w); return e; }
        w->fds[0] = tn_os_high_fd(raw[0]);
        w->fds[1] = tn_os_high_fd(raw[1]);
        if (w->fds[0] < 0 || w->fds[1] < 0) { int64_t e = tn_os_errno(); tn_sig_free(w); return e; }
        fcntl(w->fds[0], F_SETFL, fcntl(w->fds[0], F_GETFL) | O_NONBLOCK);
        fcntl(w->fds[1], F_SETFL, fcntl(w->fds[1], F_GETFL) | O_NONBLOCK);
    }
#endif
    if (token) w->token = tn_cancel_clone(token);
    tn_gc_lock(&tn_sig_lock);
    for (i = 0; i < TN_SIG_SLOTS; i++) if (!tn_sig_slots[i]) { slot = i; break; }
    if (slot < 0) {
        tn_gc_unlock(&tn_sig_lock);
        tn_sig_free(w);
        return tn_os_err(TN_OSK_OTHER, 0);
    }
    /* The slot is published before the handler is installed, so the first signal after `watch` returns is seen. */
    __atomic_store_n(&tn_sig_slots[slot], w, __ATOMIC_RELEASE);
    r = tn_sig_install(w->mask, take_over, installed);
    if (r < 0) {
        __atomic_store_n(&tn_sig_slots[slot], (tn_sig_watcher*)0, __ATOMIC_RELEASE);
        tn_gc_unlock(&tn_sig_lock);
        while (__atomic_load_n(&tn_sig_active, __ATOMIC_SEQ_CST)) { }
        tn_sig_free(w);
        return r;
    }
    tn_gc_unlock(&tn_sig_lock);
    return (int64_t)(intptr_t)w;
}

int64_t tn_os_signal_close(int64_t handle) {
    tn_sig_watcher* w = (tn_sig_watcher*)(intptr_t)handle;
    int i;
    if (!w) return 0;
    tn_gc_lock(&tn_sig_lock);
    for (i = 0; i < TN_SIG_SLOTS; i++)
        if (tn_sig_slots[i] == w) __atomic_store_n(&tn_sig_slots[i], (tn_sig_watcher*)0, __ATOMIC_RELEASE);
    tn_sig_uninstall(w->mask);
    tn_gc_unlock(&tn_sig_lock);
    /* A handler that read the slot before it was cleared finishes before the watcher is freed. */
    while (__atomic_load_n(&tn_sig_active, __ATOMIC_SEQ_CST)) { }
    tn_sig_free(w);
    return 0;
}

/* The next pending kind (1..3), waiting up to `timeout_ms` (negative: no deadline) or until `token` is set. */
int64_t tn_os_signal_wait(int64_t handle, int64_t timeout_ms, int64_t token) {
    tn_sig_watcher* w = (tn_sig_watcher*)(intptr_t)handle;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    int64_t start = tn_clock_monotonic_ns();
    tn_os_ok();
    for (;;) {
        int64_t left = -1;
        int kind = tn_sig_take(w);
        if (kind) return kind;
        if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) return TN_OS_PIPE_CANCELLED;
        if (timeout_ms >= 0) {
            left = timeout_ms - (tn_clock_monotonic_ns() - start) / 1000000;
            if (left <= 0) return TN_OS_PIPE_TIMED_OUT;
        }
#if defined(_WIN32)
        {
            HANDLE hs[2];
            DWORD n = 1;
            DWORD span = left < 0 ? INFINITE : (DWORD)(left > 0x7FFFFFFE ? 0x7FFFFFFE : left);
            DWORD r = 0;
            hs[0] = w->event;
            if (t && t->event) { hs[1] = t->event; n = 2; }
            else if (t && (span == INFINITE || span > 20)) span = 20;
            TN_GC_BLOCKING(r = WaitForMultipleObjects(n, hs, FALSE, span));
            if (r == WAIT_FAILED) return tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError());
        }
#else
        {
            struct pollfd fds[2];
            nfds_t n = 1;
            int span = left < 0 ? -1 : (int)(left > 2147483646 ? 2147483646 : left);
            int pr = 0;
            fds[0].fd = w->fds[0];
            fds[0].events = POLLIN;
            fds[0].revents = 0;
            if (t && t->fds[0] >= 0) {
                fds[1].fd = t->fds[0];
                fds[1].events = POLLIN;
                fds[1].revents = 0;
                n = 2;
            } else if (t && (span < 0 || span > 20)) span = 20;
            TN_GC_BLOCKING(pr = poll(fds, n, span));
            if (pr < 0 && errno != EINTR) return tn_os_errno();
            if (fds[0].revents & POLLIN) {
                char drain[64];
                while (read(w->fds[0], drain, sizeof(drain)) > 0) { }
            }
        }
#endif
    }
}

#else

int64_t tn_os_signal_watch(uint64_t mask, int64_t take_over, int64_t token) {
    (void)mask; (void)take_over; (void)token;
    tn_os_ok();
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_signal_close(int64_t handle) { (void)handle; return 0; }
int64_t tn_os_signal_wait(int64_t handle, int64_t timeout_ms, int64_t token) {
    (void)handle; (void)timeout_ms; (void)token;
    tn_os_ok();
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}

#endif

/* `ChildProcess.send_signal` (section 2.35 item 6): POSIX sends the signal to the child, or to its group under
   `ManagedGroup`; Windows has no equivalent for a child that shares this console group, and answers `Unsupported`. */
#if defined(__unix__) || defined(__APPLE__)
int64_t tn_os_child_send_signal(int64_t child, int64_t kind) {
    tn_os_child* c = (tn_os_child*)(intptr_t)child;
    int sig = kind == 1 ? SIGINT : kind == 2 ? SIGTERM : kind == 3 ? SIGHUP : 0;
    tn_os_ok();
    if (!sig) return tn_os_err(TN_OSK_INVALID_MODE, 0);
    if (kill(c->group ? -c->pid : c->pid, sig) != 0) return tn_os_errno();
    return 0;
}
#else
int64_t tn_os_child_send_signal(int64_t child, int64_t kind) {
    (void)child; (void)kind;
    tn_os_ok();
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
#endif

/* Directory watching (Phase 51 section 2.36). A watcher owns its own handle (Windows: the directory opened again from
   its verified parent with asynchronous I/O; Linux: an inotify instance whose watches were added through
   `/proc/self/fd/N` of verified descriptors) and a queue of decoded events. Codes: 1 Created, 2 Removed, 3 Modified,
   4 Renamed, 5 Overflow; `TN_OS_WATCH_GONE` once the watched directory is gone and the queue is empty. Names are
   WTF-8 (Windows) or raw bytes (POSIX), relative to the watched directory, with `/` separators. */
#define TN_OS_WATCH_GONE (-102)

#if defined(_WIN32) || defined(__linux__)
typedef struct {
    int kind;
    unsigned char* a;
    size_t alen;
    unsigned char* b;
    size_t blen;
} tn_watch_event;

typedef struct {
    tn_watch_event* items;
    size_t head, len, cap;
    tn_watch_event current;
    int dead;
} tn_watch_queue;

static unsigned char* tn_watch_dup(const unsigned char* s, size_t n) {
    unsigned char* p = (unsigned char*)malloc(n + 1);
    if (!p) return 0;
    if (n) memcpy(p, s, n);
    p[n] = 0;
    return p;
}

static void tn_watch_event_free(tn_watch_event* e) {
    free(e->a);
    free(e->b);
    e->a = e->b = 0;
    e->alen = e->blen = 0;
}

/* Takes ownership of `a` and `b`. A failed allocation degrades to an `Overflow`, the event that means "rescan". */
static void tn_watch_push(tn_watch_queue* q, int kind, unsigned char* a, size_t alen, unsigned char* b, size_t blen) {
    tn_watch_event* e;
    if (q->head > 0 && q->head == q->len) q->head = q->len = 0;
    if (q->len == q->cap) {
        size_t cap = q->cap ? q->cap * 2 : 16;
        tn_watch_event* grown = (tn_watch_event*)realloc(q->items, cap * sizeof(tn_watch_event));
        if (!grown) {
            free(a);
            free(b);
            if (q->len > q->head && q->items[q->len - 1].kind == 5) return;
            if (q->len == q->cap) return;
            kind = 5; a = b = 0; alen = blen = 0;
        } else {
            q->items = grown;
            q->cap = cap;
        }
    }
    /* Two overflows in a row say nothing more than one. */
    if (kind == 5 && q->len > q->head && q->items[q->len - 1].kind == 5) return;
    e = &q->items[q->len++];
    e->kind = kind;
    e->a = a;
    e->alen = alen;
    e->b = b;
    e->blen = blen;
}

/* Moves the next queued event into `current` (freeing the previous one); 0 when the queue is empty. */
static int tn_watch_pop(tn_watch_queue* q) {
    tn_watch_event_free(&q->current);
    q->current.kind = 0;
    if (q->head == q->len) return 0;
    q->current = q->items[q->head++];
    return q->current.kind;
}

static void tn_watch_queue_free(tn_watch_queue* q) {
    size_t i;
    for (i = q->head; i < q->len; i++) tn_watch_event_free(&q->items[i]);
    tn_watch_event_free(&q->current);
    free(q->items);
}
#endif

#if defined(_WIN32)

typedef struct {
    tn_watch_queue q;
    HANDLE dir;
    HANDLE event;
    OVERLAPPED ov;
    int armed;
    int recursive;
    DWORD buf[16384]; /* 64 KiB, DWORD-aligned as ReadDirectoryChangesW requires */
} tn_os_watcher;

static int tn_watch_arm(tn_os_watcher* w) {
    BOOL ok;
    memset(&w->ov, 0, sizeof(w->ov));
    w->ov.hEvent = w->event;
    ResetEvent(w->event);
    ok = ReadDirectoryChangesW(w->dir, w->buf, sizeof(w->buf), w->recursive ? TRUE : FALSE,
                               FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE |
                                   FILE_NOTIFY_CHANGE_LAST_WRITE,
                               0, &w->ov, 0);
    w->armed = ok ? 1 : 0;
    return ok;
}

static unsigned char* tn_watch_name(const WCHAR* p, size_t n, size_t* out) {
    size_t need = n * 3 + 4, i;
    unsigned char* s = (unsigned char*)malloc(need + 1);
    if (!s) { *out = 0; return 0; }
    *out = tn_os_wtf8_from_wide(p, n, s, need);
    for (i = 0; i < *out; i++) if (s[i] == '\\') s[i] = '/';
    s[*out] = 0;
    return s;
}

static void tn_watch_decode(tn_os_watcher* w, DWORD got) {
    unsigned char* pending = 0;
    size_t pending_len = 0;
    unsigned char* p = (unsigned char*)w->buf;
    if (got == 0) {
        tn_watch_push(&w->q, 5, 0, 0, 0, 0);
        return;
    }
    for (;;) {
        FILE_NOTIFY_INFORMATION* fi = (FILE_NOTIFY_INFORMATION*)p;
        size_t n = 0;
        unsigned char* name = tn_watch_name(fi->FileName, fi->FileNameLength / 2, &n);
        if (fi->Action == FILE_ACTION_RENAMED_OLD_NAME) {
            if (pending) tn_watch_push(&w->q, 2, pending, pending_len, 0, 0);
            pending = name;
            pending_len = n;
        } else if (fi->Action == FILE_ACTION_RENAMED_NEW_NAME && pending) {
            tn_watch_push(&w->q, 4, pending, pending_len, name, n);
            pending = 0;
        } else {
            if (pending) { tn_watch_push(&w->q, 2, pending, pending_len, 0, 0); pending = 0; }
            switch (fi->Action) {
            case FILE_ACTION_ADDED: case FILE_ACTION_RENAMED_NEW_NAME: tn_watch_push(&w->q, 1, name, n, 0, 0); break;
            case FILE_ACTION_REMOVED: tn_watch_push(&w->q, 2, name, n, 0, 0); break;
            default: tn_watch_push(&w->q, 3, name, n, 0, 0); break;
            }
        }
        if (!fi->NextEntryOffset) break;
        p += fi->NextEntryOffset;
    }
    if (pending) tn_watch_push(&w->q, 2, pending, pending_len, 0, 0);
}

int64_t tn_os_watch_open(int64_t parent, uint64_t name, uint64_t name_len, int64_t recursive) {
    tn_os_watcher* w;
    int64_t h;
    tn_os_ok();
    /* FILE_OPEN, FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT and no FILE_SYNCHRONOUS_IO_*: asynchronous. */
    h = tn_os_nt_open(parent, name, name_len, FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE, 1,
                      0x1UL | 0x00200000UL);
    if (h < 0) return h;
    w = (tn_os_watcher*)calloc(1, sizeof(tn_os_watcher));
    if (!w) { CloseHandle((HANDLE)(intptr_t)h); return tn_os_err(TN_OSK_OTHER, ERROR_NOT_ENOUGH_MEMORY); }
    w->dir = (HANDLE)(intptr_t)h;
    w->recursive = recursive != 0;
    w->event = CreateEventW(0, TRUE, FALSE, 0);
    if (!w->event || !tn_watch_arm(w)) {
        DWORD e = GetLastError();
        if (w->event) CloseHandle(w->event);
        CloseHandle(w->dir);
        free(w);
        return tn_os_err(tn_os_kind_win32(e), (int32_t)e);
    }
    return (int64_t)(intptr_t)w;
}

int64_t tn_os_watch_next(int64_t handle, int64_t timeout_ms, int64_t token) {
    tn_os_watcher* w = (tn_os_watcher*)(intptr_t)handle;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    int64_t start = tn_clock_monotonic_ns();
    tn_os_ok();
    for (;;) {
        int64_t left = -1;
        int kind = tn_watch_pop(&w->q);
        if (kind) return kind;
        if (w->q.dead) return TN_OS_WATCH_GONE;
        if (!w->armed && !tn_watch_arm(w)) {
            /* The watched directory is gone (or replaced): one rescan hint, then the end. */
            w->q.dead = 1;
            tn_watch_push(&w->q, 5, 0, 0, 0, 0);
            continue;
        }
        if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) return TN_OS_PIPE_CANCELLED;
        if (timeout_ms >= 0) {
            left = timeout_ms - (tn_clock_monotonic_ns() - start) / 1000000;
            if (left <= 0) {
                if (WaitForSingleObject(w->event, 0) != WAIT_OBJECT_0) return TN_OS_PIPE_TIMED_OUT;
                left = 0;
            }
        }
        {
            HANDLE hs[2];
            DWORD n = 1, r = 0, got = 0;
            DWORD span = left < 0 ? INFINITE : (DWORD)(left > 0x7FFFFFFE ? 0x7FFFFFFE : left);
            hs[0] = w->event;
            if (t && t->event) { hs[1] = t->event; n = 2; }
            else if (t && (span == INFINITE || span > 20)) span = 20;
            TN_GC_BLOCKING(r = WaitForMultipleObjects(n, hs, FALSE, span));
            if (r == WAIT_FAILED) return tn_os_err(TN_OSK_OTHER, (int32_t)GetLastError());
            if (r != WAIT_OBJECT_0) continue;
            w->armed = 0;
            if (!GetOverlappedResult(w->dir, &w->ov, &got, FALSE)) {
                DWORD e = GetLastError();
                if (e == ERROR_NOTIFY_ENUM_DIR) { tn_watch_push(&w->q, 5, 0, 0, 0, 0); continue; }
                w->q.dead = 1;
                tn_watch_push(&w->q, 5, 0, 0, 0, 0);
                continue;
            }
            tn_watch_decode(w, got);
        }
    }
}

/* Releases every resource of the watcher, also after a failure, and reports the first real
   failure (section 2.39 item 2). Cancelling the pending read is expected: `CancelIoEx` finds
   nothing to cancel when the request already finished, and the request then ends as aborted. */
int64_t tn_os_watch_close(int64_t handle) {
    tn_os_watcher* w = (tn_os_watcher*)(intptr_t)handle;
    DWORD first = 0;
    tn_os_ok();
    if (!w) return 0;
    if (w->armed) {
        DWORD got = 0;
        if (!CancelIoEx(w->dir, &w->ov)) {
            DWORD e = GetLastError();
            if (e != ERROR_NOT_FOUND && first == 0) first = e;
        }
        if (!GetOverlappedResult(w->dir, &w->ov, &got, TRUE)) {
            DWORD e = GetLastError();
            if (e != ERROR_OPERATION_ABORTED && e != ERROR_NOTIFY_ENUM_DIR && first == 0) first = e;
        }
    }
    if (!CloseHandle(w->dir) && first == 0) first = GetLastError();
    if (!CloseHandle(w->event) && first == 0) first = GetLastError();
    tn_watch_queue_free(&w->q);
    free(w);
    if (first != 0) return TN_FAULT_WATCH_CLOSE(tn_os_err(tn_os_kind_win32(first), (int32_t)first));
    return TN_FAULT_WATCH_CLOSE(0);
}

#elif defined(__linux__)
#include <sys/inotify.h>

typedef struct {
    int wd;
    int fd;
    unsigned char* rel;
    size_t rel_len;
} tn_watch_dir;

typedef struct {
    tn_watch_queue q;
    int ifd;
    int recursive;
    tn_watch_dir* dirs;
    size_t ndirs, capdirs;
    /* The parent of the watched directory, watched for the directory's own name: the watcher keeps the directory
       open, so its inode outlives `rmdir` and Linux reports nothing on the directory itself. */
    int parent_fd;
    int parent_wd;
    unsigned char* name;
    size_t name_len;
} tn_os_watcher;

#define TN_WATCH_MASK (IN_CREATE | IN_DELETE | IN_MODIFY | IN_CLOSE_WRITE | IN_MOVED_FROM | IN_MOVED_TO | \
                       IN_DELETE_SELF | IN_MOVE_SELF | IN_ONLYDIR)

static tn_watch_dir* tn_watch_find(tn_os_watcher* w, int wd) {
    size_t i;
    for (i = 0; i < w->ndirs; i++) if (w->dirs[i].wd == wd) return &w->dirs[i];
    return 0;
}

static unsigned char* tn_watch_join(const unsigned char* rel, size_t rel_len, const char* name, size_t* out) {
    size_t n = strlen(name);
    unsigned char* s = (unsigned char*)malloc(rel_len + 1 + n + 1);
    size_t o = 0;
    if (!s) { *out = 0; return 0; }
    if (rel_len) { memcpy(s, rel, rel_len); o = rel_len; s[o++] = '/'; }
    memcpy(s + o, name, n);
    o += n;
    s[o] = 0;
    *out = o;
    return s;
}

/* Adds a watch on the verified descriptor `fd` (kept open: a child is opened from it with `O_NOFOLLOW`). */
static int tn_watch_add(tn_os_watcher* w, int fd, unsigned char* rel, size_t rel_len) {
    char path[64];
    int wd;
    snprintf(path, sizeof(path), "/proc/self/fd/%d", fd);
    wd = inotify_add_watch(w->ifd, path, TN_WATCH_MASK);
    if (wd < 0) { close(fd); free(rel); return -1; }
    if (tn_watch_find(w, wd)) { close(fd); free(rel); return 0; }
    if (w->ndirs == w->capdirs) {
        size_t cap = w->capdirs ? w->capdirs * 2 : 8;
        tn_watch_dir* grown = (tn_watch_dir*)realloc(w->dirs, cap * sizeof(tn_watch_dir));
        if (!grown) { inotify_rm_watch(w->ifd, wd); close(fd); free(rel); return -1; }
        w->dirs = grown;
        w->capdirs = cap;
    }
    w->dirs[w->ndirs].wd = wd;
    w->dirs[w->ndirs].fd = fd;
    w->dirs[w->ndirs].rel = rel;
    w->dirs[w->ndirs].rel_len = rel_len;
    w->ndirs++;
    return 0;
}

/* Watches every directory beneath `fd` (already watched). With `report`, every entry found is also a `Created`:
   this closes the race between a directory appearing and its watch being added. */
static void tn_watch_scan(tn_os_watcher* w, int fd, const unsigned char* rel, size_t rel_len, int report) {
    int copy = dup(fd);
    DIR* d;
    struct dirent* ent;
    if (copy < 0) { tn_watch_push(&w->q, 5, 0, 0, 0, 0); return; }
    d = fdopendir(copy);
    if (!d) { close(copy); tn_watch_push(&w->q, 5, 0, 0, 0, 0); return; }
    rewinddir(d);
    while ((ent = readdir(d)) != 0) {
        size_t n = 0;
        unsigned char* path;
        int child;
        if (!strcmp(ent->d_name, ".") || !strcmp(ent->d_name, "..")) continue;
        if (report) {
            path = tn_watch_join(rel, rel_len, ent->d_name, &n);
            if (path) tn_watch_push(&w->q, 1, path, n, 0, 0);
        }
        child = openat(fd, ent->d_name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
        if (child < 0) continue;
        path = tn_watch_join(rel, rel_len, ent->d_name, &n);
        if (!path) { close(child); continue; }
        if (tn_watch_add(w, child, path, n) == 0) {
            tn_watch_dir* added = &w->dirs[w->ndirs - 1];
            if (added->fd == child) tn_watch_scan(w, child, added->rel, added->rel_len, report);
        } else {
            tn_watch_push(&w->q, 5, 0, 0, 0, 0);
        }
    }
    closedir(d);
}

static void tn_watch_drop_all_below(tn_os_watcher* w) {
    size_t i;
    for (i = 1; i < w->ndirs; i++) {
        inotify_rm_watch(w->ifd, w->dirs[i].wd);
        close(w->dirs[i].fd);
        free(w->dirs[i].rel);
    }
    if (w->ndirs > 1) w->ndirs = 1;
}

static void tn_watch_handle(tn_os_watcher* w, struct inotify_event* e, struct inotify_event* next) {
    tn_watch_dir* dir;
    size_t n = 0, m = 0;
    unsigned char* path;
    if (e->mask & IN_Q_OVERFLOW) { tn_watch_push(&w->q, 5, 0, 0, 0, 0); return; }
    if (e->wd == w->parent_wd) {
        if ((e->mask & (IN_DELETE | IN_MOVED_FROM)) && e->len && strlen(e->name) == w->name_len &&
            !memcmp(e->name, w->name, w->name_len) && !w->q.dead) {
            w->q.dead = 1;
            tn_watch_push(&w->q, 5, 0, 0, 0, 0);
        }
        return;
    }
    dir = tn_watch_find(w, e->wd);
    if (!dir) return;
    if (e->mask & (IN_DELETE_SELF | IN_MOVE_SELF | IN_IGNORED)) {
        if (dir == &w->dirs[0]) {
            w->q.dead = 1;
            tn_watch_push(&w->q, 5, 0, 0, 0, 0);
        }
        return;
    }
    if (!e->len) return;
    path = tn_watch_join(dir->rel, dir->rel_len, e->name, &n);
    if (!path) { tn_watch_push(&w->q, 5, 0, 0, 0, 0); return; }
    if (e->mask & IN_MOVED_FROM) {
        if (next && (next->mask & IN_MOVED_TO) && next->cookie == e->cookie) {
            tn_watch_dir* to = tn_watch_find(w, next->wd);
            unsigned char* other = to ? tn_watch_join(to->rel, to->rel_len, next->name, &m) : 0;
            if (other) tn_watch_push(&w->q, 4, path, n, other, m);
            else tn_watch_push(&w->q, 2, path, n, 0, 0);
        } else {
            tn_watch_push(&w->q, 2, path, n, 0, 0);
        }
        if (w->recursive && (e->mask & IN_ISDIR)) {
            /* The watches below carry their old paths: rebuild them and say so. */
            tn_watch_drop_all_below(w);
            tn_watch_scan(w, w->dirs[0].fd, w->dirs[0].rel, w->dirs[0].rel_len, 0);
            tn_watch_push(&w->q, 5, 0, 0, 0, 0);
        }
        return;
    }
    if (e->mask & (IN_CREATE | IN_MOVED_TO)) {
        tn_watch_push(&w->q, 1, path, n, 0, 0);
        if (w->recursive && (e->mask & IN_ISDIR)) {
            int child = openat(dir->fd, e->name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
            if (child >= 0) {
                unsigned char* rel = tn_watch_join(dir->rel, dir->rel_len, e->name, &m);
                if (rel && tn_watch_add(w, child, rel, m) == 0) {
                    tn_watch_dir* added = &w->dirs[w->ndirs - 1];
                    if (added->fd == child) tn_watch_scan(w, child, added->rel, added->rel_len, 1);
                } else {
                    if (!rel) close(child);
                    tn_watch_push(&w->q, 5, 0, 0, 0, 0);
                }
            }
        }
        return;
    }
    if (e->mask & IN_DELETE) {
        if (e->mask & IN_ISDIR) {
            /* Release the removed subdirectory's watch and descriptor. */
            size_t i;
            for (i = 1; i < w->ndirs; i++) {
                if (w->dirs[i].rel_len == n && !memcmp(w->dirs[i].rel, path, n)) {
                    inotify_rm_watch(w->ifd, w->dirs[i].wd);
                    close(w->dirs[i].fd);
                    free(w->dirs[i].rel);
                    w->dirs[i] = w->dirs[w->ndirs - 1];
                    w->ndirs--;
                    break;
                }
            }
        }
        tn_watch_push(&w->q, 2, path, n, 0, 0);
        return;
    }
    tn_watch_push(&w->q, 3, path, n, 0, 0);
}

int64_t tn_os_watch_open(int64_t parent, uint64_t name, uint64_t name_len, int64_t recursive) {
    tn_os_watcher* w;
    int64_t fd = tn_os_open(parent, name, name_len, TN_OS_DIRECTORY | TN_OS_READ);
    if (fd < 0) return fd;
    tn_os_ok();
    w = (tn_os_watcher*)calloc(1, sizeof(tn_os_watcher));
    if (!w) { close((int)fd); return tn_os_err(TN_OSK_OTHER, ENOMEM); }
    w->recursive = recursive != 0;
    w->ifd = inotify_init1(IN_CLOEXEC | IN_NONBLOCK);
    if (w->ifd < 0) { int64_t e = tn_os_errno(); close((int)fd); free(w); return e; }
    if (tn_watch_add(w, (int)fd, 0, 0) != 0) {
        int64_t e = tn_os_errno();
        close(w->ifd);
        free(w->dirs);
        free(w);
        return e;
    }
    {
        char path[64];
        w->parent_fd = fcntl((int)parent, F_DUPFD_CLOEXEC, 3);
        w->parent_wd = -1;
        w->name = tn_watch_dup((const unsigned char*)(uintptr_t)name, (size_t)name_len);
        w->name_len = (size_t)name_len;
        if (w->parent_fd >= 0) {
            snprintf(path, sizeof(path), "/proc/self/fd/%d", w->parent_fd);
            w->parent_wd = inotify_add_watch(w->ifd, path, IN_DELETE | IN_MOVED_FROM | IN_ONLYDIR);
        }
    }
    if (w->recursive) tn_watch_scan(w, (int)fd, 0, 0, 0);
    /* Overflows a scan pushed while setting up are not news to the caller. */
    tn_watch_queue_free(&w->q);
    memset(&w->q, 0, sizeof(w->q));
    return (int64_t)(intptr_t)w;
}

int64_t tn_os_watch_next(int64_t handle, int64_t timeout_ms, int64_t token) {
    tn_os_watcher* w = (tn_os_watcher*)(intptr_t)handle;
    tn_cancel_token* t = (tn_cancel_token*)(intptr_t)token;
    int64_t start = tn_clock_monotonic_ns();
    tn_os_ok();
    for (;;) {
        int64_t left = -1;
        char buf[65536] __attribute__((aligned(__alignof__(struct inotify_event))));
        ssize_t got;
        int kind = tn_watch_pop(&w->q);
        if (kind) return kind;
        if (w->q.dead) return TN_OS_WATCH_GONE;
        got = read(w->ifd, buf, sizeof(buf));
        if (got > 0) {
            char* p = buf;
            while (p < buf + got) {
                struct inotify_event* e = (struct inotify_event*)p;
                char* q = p + sizeof(struct inotify_event) + e->len;
                struct inotify_event* next = q < buf + got ? (struct inotify_event*)q : 0;
                tn_watch_handle(w, e, next);
                if (next && (e->mask & IN_MOVED_FROM) && (next->mask & IN_MOVED_TO) && next->cookie == e->cookie)
                    q += sizeof(struct inotify_event) + next->len;
                p = q;
            }
            continue;
        }
        if (got < 0 && errno != EAGAIN && errno != EINTR) return tn_os_errno();
        if (t && __atomic_load_n(&t->flag, __ATOMIC_ACQUIRE)) return TN_OS_PIPE_CANCELLED;
        if (timeout_ms >= 0) {
            left = timeout_ms - (tn_clock_monotonic_ns() - start) / 1000000;
            if (left <= 0) return TN_OS_PIPE_TIMED_OUT;
        }
        {
            struct pollfd fds[2];
            nfds_t n = 1;
            int span = left < 0 ? -1 : (int)(left > 2147483646 ? 2147483646 : left);
            int pr = 0;
            fds[0].fd = w->ifd;
            fds[0].events = POLLIN;
            fds[0].revents = 0;
            if (t && t->fds[0] >= 0) {
                fds[1].fd = t->fds[0];
                fds[1].events = POLLIN;
                fds[1].revents = 0;
                n = 2;
            } else if (t && (span < 0 || span > 20)) span = 20;
            TN_GC_BLOCKING(pr = poll(fds, n, span));
            if (pr < 0 && errno != EINTR) return tn_os_errno();
        }
    }
}

/* Releases every resource of the watcher, also after a failure, and reports the first real
   failure (section 2.39 item 2). `EINTR` is not a failure here: Linux releases the descriptor. */
int64_t tn_os_watch_close(int64_t handle) {
    tn_os_watcher* w = (tn_os_watcher*)(intptr_t)handle;
    size_t i;
    int first = 0;
    tn_os_ok();
    if (!w) return 0;
    for (i = 0; i < w->ndirs; i++) {
        if (close(w->dirs[i].fd) != 0 && errno != EINTR && first == 0) first = errno;
        free(w->dirs[i].rel);
    }
    free(w->dirs);
    if (close(w->ifd) != 0 && errno != EINTR && first == 0) first = errno;
    if (w->parent_fd >= 0 && close(w->parent_fd) != 0 && errno != EINTR && first == 0) first = errno;
    free(w->name);
    tn_watch_queue_free(&w->q);
    free(w);
    if (first != 0) {
        errno = first;
        return TN_FAULT_WATCH_CLOSE(tn_os_errno());
    }
    return TN_FAULT_WATCH_CLOSE(0);
}

#else

int64_t tn_os_watch_open(int64_t parent, uint64_t name, uint64_t name_len, int64_t recursive) {
    (void)parent; (void)name; (void)name_len; (void)recursive;
    tn_os_ok();
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_watch_next(int64_t handle, int64_t timeout_ms, int64_t token) {
    (void)handle; (void)timeout_ms; (void)token;
    tn_os_ok();
    return tn_os_err(TN_OSK_UNSUPPORTED, 0);
}
int64_t tn_os_watch_close(int64_t handle) { (void)handle; return 0; }

#endif

/* The names of the event `next` returned: `which` 0 is the path, 1 the new path of a rename. */
#if defined(_WIN32) || defined(__linux__)
int64_t tn_os_watch_name_len(int64_t handle, int64_t which) {
    tn_watch_queue* q = &((tn_os_watcher*)(intptr_t)handle)->q;
    return (int64_t)(which ? q->current.blen : q->current.alen);
}
int64_t tn_os_watch_name_copy(int64_t handle, int64_t which, uint64_t dest, uint64_t cap) {
    tn_watch_queue* q = &((tn_os_watcher*)(intptr_t)handle)->q;
    const unsigned char* s = which ? q->current.b : q->current.a;
    size_t n = which ? q->current.blen : q->current.alen;
    if (n > cap) n = (size_t)cap;
    if (n) memcpy((void*)(uintptr_t)dest, s, n);
    return (int64_t)n;
}
#else
int64_t tn_os_watch_name_len(int64_t handle, int64_t which) { (void)handle; (void)which; return 0; }
int64_t tn_os_watch_name_copy(int64_t handle, int64_t which, uint64_t dest, uint64_t cap) {
    (void)handle; (void)which; (void)dest; (void)cap;
    return 0;
}
#endif

/* `core.parse` (Phase 50 section 5.12): the library has already checked the decimal grammar, so these only
   convert. `strtod`/`strtof` round correctly; an overflow is infinity, which the library reports as
   `OutOfRange`. The text is copied so it is NUL-terminated. */
static char* tn_parse_copy(uint64_t ptr, uint64_t len, char* small, size_t cap) {
    char* buf = len < cap ? small : (char*)malloc((size_t)len + 1);
    if (!buf) return 0;
    if (len) memcpy(buf, (const void*)(uintptr_t)ptr, (size_t)len);
    buf[len] = 0;
    return buf;
}
double tn_parse_f64(uint64_t ptr, uint64_t len) {
    char small[128];
    char* buf = tn_parse_copy(ptr, len, small, sizeof small);
    double v;
    if (!buf) { fputs("typednative: allocation failure\n", stderr); abort(); }
    v = strtod(buf, 0);
    if (buf != small) free(buf);
    return v;
}
float tn_parse_f32(uint64_t ptr, uint64_t len) {
    char small[128];
    char* buf = tn_parse_copy(ptr, len, small, sizeof small);
    float v;
    if (!buf) { fputs("typednative: allocation failure\n", stderr); abort(); }
    v = strtof(buf, 0);
    if (buf != small) free(buf);
    return v;
}

/* A `ChildProcess` dropped without `wait`, `force_stop` or `detach` (OS-Q6): the process ends with
   the abort policy of Phase 53 section 2.9. */
void tn_os_child_leaked(void) {
    fputs("typednative: child process dropped without wait or detach\n", stderr);
    fflush(stderr);
    abort();
}

/* --- System blocks (Phase 50 §5.11) ----------------------------------------
   `SystemAllocator` allocates outside the collector's list: nothing scans these
   blocks and nothing reclaims them on the owner's behalf. Every block stores
   its `malloc` base just before the (possibly over-aligned) payload, because
   `tn_dealloc`/`tn_default_dealloc` receive only the pointer and must release
   the exact base without the original `Layout`. `resize` has no portable
   in-place form, so it always refuses; `remap` is the moving path and preserves
   the bytes. */
void* tn_system_alloc(uint64_t size, uint64_t align) {
    size_t n = (size_t)(size > 0 ? size : 1);
    size_t a = (size_t)(align > 0 ? align : 1);
    size_t total;
    void* base;
    uintptr_t raw;
    uintptr_t aligned;
    if (n > SIZE_MAX - a - sizeof(void*)) return 0;
    total = n + a + sizeof(void*);
    base = malloc(total);
    if (!base) return 0;
    raw = (uintptr_t)base + sizeof(void*);
    aligned = (raw + (a - 1)) & ~(uintptr_t)(a - 1);
    ((void**)aligned)[-1] = base;
    TN_COUNT_ALLOC();
    return (void*)aligned;
}
void tn_system_free(void* p, uint64_t align) {
    (void)align;
    if (!p) return;
    TN_COUNT_FREE();
    free(((void**)p)[-1]);
}
int tn_system_resize(void* p, uint64_t old_size, uint64_t new_size, uint64_t align) {
    (void)p;
    (void)old_size;
    (void)new_size;
    (void)align;
    return 0;
}
#ifndef TN_SYSTEM_REALLOC
#define TN_SYSTEM_REALLOC realloc
#endif
void* tn_system_realloc(void* p, uint64_t old_size, uint64_t new_size, uint64_t align) {
    size_t oldn = (size_t)(old_size > 0 ? old_size : 1);
    size_t newn = (size_t)(new_size > 0 ? new_size : 1);
    if (!p) return tn_system_alloc(new_size, align);
    if (new_size >= 32768 && align <= sizeof(void*)) {
        void* base;
        void* q;
        /* Valid power-of-two alignments up to pointer size put the payload
           exactly one pointer past malloc's base, even after realloc moves it.
           Never pass the payload to realloc; failure must leave it live. */
        if (new_size > SIZE_MAX - sizeof(void*)) return 0;
        base = TN_SYSTEM_REALLOC(((void**)p)[-1], newn + sizeof(void*));
        if (!base) return 0;
        q = (unsigned char*)base + sizeof(void*);
        ((void**)q)[-1] = base;
        /* Preserve the allocate/free pair observed on the copying fallback. */
        TN_COUNT_ALLOC();
        TN_COUNT_FREE();
        return q;
    }
    {
        void* q = tn_system_alloc(new_size, align);
        if (!q) return 0;
        memcpy(q, p, oldn < newn ? oldn : newn);
        tn_system_free(p, align);
        return q;
    }
}
/* The mode default's resize/remap hooks: the collecting runtime cannot resize a
   block inside its header, so both refuse. The no-GC runtime variant forwards
   these to the system path (Phase 18 §13). */
int tn_default_resize(void* p, uint64_t old_size, uint64_t new_size, uint64_t align) {
#ifdef TN_NO_GC
    return tn_system_resize(p, old_size, new_size, align);
#else
    (void)p;
    (void)old_size;
    (void)new_size;
    (void)align;
    return 0;
#endif
}
void* tn_default_remap(void* p, uint64_t old_size, uint64_t new_size, uint64_t align) {
#ifdef TN_NO_GC
    return tn_system_realloc(p, old_size, new_size, align);
#else
    (void)p;
    (void)old_size;
    (void)new_size;
    (void)align;
    return 0;
#endif
}
/* The explicit collector block (`GcAllocator.allocate_atomic`): always managed
   storage with the byte descriptor, even inside a region. */
void* tn_gc_alloc_atomic(uint64_t size, uint64_t align) {
#ifdef TN_NO_GC
    (void)size;
    (void)align;
    tn_no_gc_abort();
    return 0;
#else
    return tn_gc_alloc_gc(
        (size_t)(size > 0 ? size : 1),
        (size_t)(align > 0 ? align : 1),
        &tn_desc_bytes);
#endif
}

"#,
    include_str!("channel_wait.c"),
    r#"
/* Bounded channels, design §26. The first word holds the lock and closed
   flag. Head, tail and capacity follow. Under the lock, head < capacity
   and 0 <= tail - head <= capacity. Publication and retirement use the
   same lock, which also orders readiness checks with waiter registration. */
static int64_t* tn_channel_fields(void* ch) { return ((int64_t*)ch) + 1; }
/* The closed flag lives in the high half of word 0 (the lock is its low 4 bytes). */
static int* tn_channel_closed_word(void* ch) { return ((int*)ch) + 1; }

void tn_channel_init(void* ch, uint64_t capacity) {
    if (capacity > INT64_MAX / 2) abort();
    int64_t* fields = tn_channel_fields(ch);
    __atomic_store_n((int*)ch, 0, __ATOMIC_RELAXED);
    fields[0] = 0;
    fields[1] = 0;
    fields[2] = capacity < 1 ? 1 : (int64_t)capacity;
    __atomic_store_n(tn_channel_closed_word(ch), 0, __ATOMIC_RELAXED); /* closed flag (Phase 47 rev 62) */
}

/* Closing a channel (Phase 47 rev 62): the closed word is set under the lock. A closed
   channel accepts no further send (it aborts: the sender broke the protocol) and
   keeps its queued elements, so a receiver drains them and then sees the end. */
static void tn_channel_closed_send_abort(void) {
    fputs("typednative: send on a closed channel\n", stderr);
    abort();
}

void tn_channel_close(void* ch) {
    tn_mutex_lock(ch);
    __atomic_store_n(tn_channel_closed_word(ch), 1, __ATOMIC_RELEASE);
    tn_mutex_unlock(ch);
    tn_channel_notify(ch, -1, 0);
}

int64_t tn_channel_is_closed(void* ch) {
    return __atomic_load_n(tn_channel_closed_word(ch), __ATOMIC_ACQUIRE);
}

enum { TN_CH_OK, TN_CH_FULL, TN_CH_CLOSED, TN_CH_TIMEOUT, TN_CH_CANCELLED };

static int tn_channel_interrupted(int64_t token, int64_t deadline) {
    if (token && tn_cancel_is_set(token)) return TN_CH_CANCELLED;
    if (deadline != INT64_MAX && tn_clock_monotonic_ns() >= deadline) return TN_CH_TIMEOUT;
    return TN_CH_OK;
}

/* Only success consumes value. Close and publication share the lock. */
int64_t tn_channel_send_status(void* ch, void* slots, uint64_t elem_size, void* value,
                               int64_t wait, int64_t token, int64_t deadline) {
    int64_t* fields = tn_channel_fields(ch);
    int64_t capacity = fields[2];
    size_t bytes = (size_t)elem_size;
    for (;;) {
        tn_mutex_lock(ch);
        int error = tn_channel_interrupted(token, deadline);
        if (error) {
            tn_mutex_unlock(ch);
            return error;
        }
        int64_t head = __atomic_load_n(&fields[0], __ATOMIC_RELAXED);
        int64_t tail = __atomic_load_n(&fields[1], __ATOMIC_RELAXED);
        if (__atomic_load_n(tn_channel_closed_word(ch), __ATOMIC_RELAXED)) {
            tn_mutex_unlock(ch);
            return TN_CH_CLOSED;
        }
        if (tail - head < capacity) {
            memcpy((char*)slots + (size_t)((tail % capacity) * bytes), value, (size_t)bytes);
            __atomic_store_n(&fields[1], tail + 1, __ATOMIC_RELEASE);
            tn_mutex_unlock(ch);
            tn_channel_notify(ch, 0, 0);
            return TN_CH_OK;
        }
        if (!wait) {
            tn_mutex_unlock(ch);
            return TN_CH_FULL;
        }
        tn_channel_park(ch, 1, token, deadline);
    }
}

void tn_channel_send(void* ch, void* slots, uint64_t elem_size, void* value) {
    if (tn_channel_send_status(ch, slots, elem_size, value, 1, 0, INT64_MAX) != TN_CH_OK)
        tn_channel_closed_send_abort();
}

/* The caller owns the lock. Retired slots must not retain stale GC roots. */
static int tn_channel_take_locked(void* ch, void* slots, uint64_t elem_size, void* out) {
    int64_t* fields = tn_channel_fields(ch);
    int64_t head = __atomic_load_n(&fields[0], __ATOMIC_RELAXED);
    if (__atomic_load_n(&fields[1], __ATOMIC_RELAXED) == head) return 0;
    size_t bytes = (size_t)elem_size;
    void* slot = (char*)slots + (size_t)(head % fields[2]) * bytes;
    memcpy(out, slot, bytes);
    memset(slot, 0, bytes);
    if (++head == fields[2]) {
        head = 0;
        fields[1] -= fields[2];
    }
    __atomic_store_n(&fields[0], head, __ATOMIC_RELEASE);
    return 1;
}

/* A failed receive leaves both the caller's output and the queue untouched. */
int64_t tn_channel_receive_status(void* ch, void* slots, uint64_t elem_size, void* out,
                                  int64_t token, int64_t deadline) {
    for (;;) {
        tn_mutex_lock(ch);
        int error = tn_channel_interrupted(token, deadline);
        if (error) {
            tn_mutex_unlock(ch);
            return error;
        }
        if (tn_channel_take_locked(ch, slots, elem_size, out)) {
            tn_mutex_unlock(ch);
            tn_channel_notify(ch, 1, 0);
            return TN_CH_OK;
        }
        if (tn_channel_is_closed(ch)) {
            tn_mutex_unlock(ch);
            return TN_CH_CLOSED;
        }
        tn_channel_park(ch, 0, token, deadline);
    }
}

int64_t tn_channel_receive_or_closed(void* ch, void* slots, uint64_t elem_size, void* out) {
    return tn_channel_receive_status(ch, slots, elem_size, out, 0, INT64_MAX) == TN_CH_OK;
}

void tn_channel_receive(void* ch, void* slots, uint64_t elem_size, void* out) {
    if (!tn_channel_receive_or_closed(ch, slots, elem_size, out)) {
        fputs("typednative: receive on a closed, empty channel\n", stderr);
        abort();
    }
}

/* Keep the entire ring visible to conservative tracing, including values
   containing managed pointers. Head is normalized on every turn, so tail
   never exceeds twice the capacity. Zero-sized values need only a sentinel. */
void* tn_channel_alloc(uint64_t count, uint64_t stride, uint64_t alignment) {
    if (!count || count > INT64_MAX / 2 || stride > PTRDIFF_MAX / count) {
        fprintf(stderr, "typednative: invalid channel capacity %llu (element size %llu)\n",
                (unsigned long long)count, (unsigned long long)stride);
        abort();
    }
    return tn_alloc_checked_aligned(stride ? (size_t)(count * stride) : 1, (size_t)alignment);
}

void tn_channel_free(void* slots) {
#ifdef TN_NO_GC
    tn_system_free(slots, 0);
#else
    (void)slots;
#endif
}

/* Copy out before releasing the slot: a producer can reuse it immediately. */
int64_t tn_channel_try_take(void* ch, void* slots, uint64_t elem_size, void* out) {
    tn_mutex_lock(ch);
    int taken = tn_channel_take_locked(ch, slots, elem_size, out);
    tn_mutex_unlock(ch);
    if (taken) tn_channel_notify(ch, 1, 0);
    return taken;
}

/* --- Counting semaphore (Phase 47 §F, design §19) --------------------------
   The permit count is caller storage: the library's `Semaphore` owns one
   `usize` word and these functions are the whole algorithm. `release` is a
   plain release increment; `try_acquire` decrements only when a permit is
   available; `acquire` spins to the collector safepoint while none is, the
   mandatory-safepoint rule the lock and channel waits follow. */
void tn_semaphore_release(void* word) {
    __atomic_add_fetch((uint64_t*)word, 1, __ATOMIC_RELEASE);
}

int64_t tn_semaphore_try_acquire(void* word) {
    uint64_t* permits = (uint64_t*)word;
    uint64_t current = __atomic_load_n(permits, __ATOMIC_ACQUIRE);
    while (current > 0) {
        if (__atomic_compare_exchange_n(permits, &current, current - 1, 0, __ATOMIC_ACQ_REL,
                                        __ATOMIC_ACQUIRE)) {
            return 1;
        }
    }
    return 0;
}

void tn_semaphore_acquire(void* word) {
    while (!tn_semaphore_try_acquire(word)) tn_gc_safepoint();
}

/* Phase 50 Arc control-block counts. Every operation is SeqCst; CAS prevents
   a weak upgrade from resurrecting a zero-strong block. The pointer addresses
   aligned uint64_t slots in the library-private allocation. The `void*`
   interface is what the backends emit for a `Ptr<T>` `extern(native)`
   parameter (the same shape as the allocator entries above). */
uint64_t tn_atomic_usize_load(void* p) {
    return __atomic_load_n((const uint64_t*)p, __ATOMIC_SEQ_CST);
}
uint64_t tn_atomic_usize_fetch_add(void* p, uint64_t value) {
    return __atomic_fetch_add((uint64_t*)p, value, __ATOMIC_SEQ_CST);
}
uint64_t tn_atomic_usize_fetch_sub(void* p, uint64_t value) {
    return __atomic_fetch_sub((uint64_t*)p, value, __ATOMIC_SEQ_CST);
}
uint64_t tn_atomic_usize_cas(void* p, uint64_t expected, uint64_t desired) {
    return __atomic_compare_exchange_n((uint64_t*)p, &expected, desired,
                                       0 /* strong CAS */, __ATOMIC_SEQ_CST,
                                       __ATOMIC_SEQ_CST) ? 1 : 0;
}

/* Scalar floating-point square root (shared by the C and LLVM backends so the
   differential suite compares identical semantics). */
float tn_sqrt_f32(float v) { return __builtin_sqrtf(v); }
double tn_sqrt_f64(double v) { return __builtin_sqrt(v); }

/* Component-wise math built-ins (shared by both backends). */
float tn_abs_f32(float v) { return __builtin_fabsf(v); }
double tn_abs_f64(double v) { return __builtin_fabs(v); }
float tn_sin_f32(float v) { return __builtin_sinf(v); }
double tn_sin_f64(double v) { return __builtin_sin(v); }
float tn_cos_f32(float v) { return __builtin_cosf(v); }
double tn_cos_f64(double v) { return __builtin_cos(v); }
float tn_tan_f32(float v) { return __builtin_tanf(v); }
double tn_tan_f64(double v) { return __builtin_tan(v); }
float tn_floor_f32(float v) { return __builtin_floorf(v); }
double tn_floor_f64(double v) { return __builtin_floor(v); }
float tn_ceil_f32(float v) { return __builtin_ceilf(v); }
double tn_ceil_f64(double v) { return __builtin_ceil(v); }
float tn_round_f32(float v) { return __builtin_roundf(v); }
double tn_round_f64(double v) { return __builtin_round(v); }
/* Phase 52 52B §26: the fraction operation toward zero, which the float-to-int
   compositions of §27-28 name. */
float tn_trunc_f32(float v) { return __builtin_truncf(v); }
double tn_trunc_f64(double v) { return __builtin_trunc(v); }
float tn_min_f32(float a, float b) {
    if (a == 0.0f && b == 0.0f) return (__builtin_signbit(a) || __builtin_signbit(b)) ? -0.0f : 0.0f;
    return __builtin_fminf(a, b);
}
double tn_min_f64(double a, double b) {
    if (a == 0.0 && b == 0.0) return (__builtin_signbit(a) || __builtin_signbit(b)) ? -0.0 : 0.0;
    return __builtin_fmin(a, b);
}
float tn_max_f32(float a, float b) {
    if (a == 0.0f && b == 0.0f) return (__builtin_signbit(a) && __builtin_signbit(b)) ? -0.0f : 0.0f;
    return __builtin_fmaxf(a, b);
}
double tn_max_f64(double a, double b) {
    if (a == 0.0 && b == 0.0) return (__builtin_signbit(a) && __builtin_signbit(b)) ? -0.0 : 0.0;
    return __builtin_fmax(a, b);
}

/* Saturating integer add/subtract (shared by both backends). */
int8_t tn_sat_add_i8(int8_t a, int8_t b) { int8_t r; if (__builtin_add_overflow(a, b, &r)) r = (b < 0) ? INT8_MIN : INT8_MAX; return r; }
int16_t tn_sat_add_i16(int16_t a, int16_t b) { int16_t r; if (__builtin_add_overflow(a, b, &r)) r = (b < 0) ? INT16_MIN : INT16_MAX; return r; }
int32_t tn_sat_add_i32(int32_t a, int32_t b) { int32_t r; if (__builtin_add_overflow(a, b, &r)) r = (b < 0) ? INT32_MIN : INT32_MAX; return r; }
int64_t tn_sat_add_i64(int64_t a, int64_t b) { int64_t r; if (__builtin_add_overflow(a, b, &r)) r = (b < 0) ? INT64_MIN : INT64_MAX; return r; }
int8_t tn_sat_sub_i8(int8_t a, int8_t b) { int8_t r; if (__builtin_sub_overflow(a, b, &r)) r = (b < 0) ? INT8_MAX : INT8_MIN; return r; }
int16_t tn_sat_sub_i16(int16_t a, int16_t b) { int16_t r; if (__builtin_sub_overflow(a, b, &r)) r = (b < 0) ? INT16_MAX : INT16_MIN; return r; }
int32_t tn_sat_sub_i32(int32_t a, int32_t b) { int32_t r; if (__builtin_sub_overflow(a, b, &r)) r = (b < 0) ? INT32_MAX : INT32_MIN; return r; }
int64_t tn_sat_sub_i64(int64_t a, int64_t b) { int64_t r; if (__builtin_sub_overflow(a, b, &r)) r = (b < 0) ? INT64_MAX : INT64_MIN; return r; }
uint8_t tn_sat_add_u8(uint8_t a, uint8_t b) { uint8_t r; if (__builtin_add_overflow(a, b, &r)) r = UINT8_MAX; return r; }
uint16_t tn_sat_add_u16(uint16_t a, uint16_t b) { uint16_t r; if (__builtin_add_overflow(a, b, &r)) r = UINT16_MAX; return r; }
uint32_t tn_sat_add_u32(uint32_t a, uint32_t b) { uint32_t r; if (__builtin_add_overflow(a, b, &r)) r = UINT32_MAX; return r; }
uint64_t tn_sat_add_u64(uint64_t a, uint64_t b) { uint64_t r; if (__builtin_add_overflow(a, b, &r)) r = UINT64_MAX; return r; }
uint8_t tn_sat_sub_u8(uint8_t a, uint8_t b) { uint8_t r; if (__builtin_sub_overflow(a, b, &r)) r = 0; return r; }
uint16_t tn_sat_sub_u16(uint16_t a, uint16_t b) { uint16_t r; if (__builtin_sub_overflow(a, b, &r)) r = 0; return r; }
uint32_t tn_sat_sub_u32(uint32_t a, uint32_t b) { uint32_t r; if (__builtin_sub_overflow(a, b, &r)) r = 0; return r; }
uint64_t tn_sat_sub_u64(uint64_t a, uint64_t b) { uint64_t r; if (__builtin_sub_overflow(a, b, &r)) r = 0; return r; }
"#,
    include_str!("std_math.c"),
    include_str!("format_float.c"),
    include_str!("json_scan.c"),
    "\n",
    include_str!("csv_scan.c"),
    "\n",
    include_str!("text_search.c"),
    "\n",
    include_str!("local_allocators.c"),
    "\n",
    include_str!("async_runtime.c"),
    "\n",
    include_str!("async_io.c"),
    "\n",
    include_str!("process_async.c"), "\n", include_str!("pool_wait.c"), "\n", include_str!("h2_event.h"), "\n",
    include_str!("h2_wait.c"), "\n", include_str!("http_file.c"),
    "\n",
    include_str!("net_async_stubs.c"),
    "\n",
    include_str!("tz_stubs.c"),
    "
",
    include_str!("unicode_stubs.c"),
    "\n",
    include_str!("regex_stubs.c"),
    "\n",
    include_str!("yaml_stubs.c"),
    // Unreachable OS wrappers may still be emitted in seeded-only programs.
    "\n__attribute__((weak)) int32_t tn_rand_fill(uint8_t *p, size_t n) { (void)p; (void)n; return -1; }\n"
);

/// The print helpers, allocation and number/bool-to-string wrappers both backends emit after
/// [`GC_RUNTIME`] (CR-runtime-c-13: one definition instead of two copies that had to
/// be edited together). The includer defines `TN_LINK` first: `static` for the C
/// backend's single translation unit, empty for the LLVM backend's separately linked
/// runtime, whose symbols the IR calls. `tn_string` must already be declared.
///
/// Not here, because the string ABI differs: `tn_string_clone`, `tn_concat_str` and
/// `tn_string_eq` return/take `tn_string` by value in C and through pointers and
/// lengths in the LLVM IR.
pub const STD_WRAPPERS: &str = r#"
TN_LINK void tn_print_str(const char* p, int64_t n) { fwrite(p, 1, (size_t)n, stdout); }
TN_LINK void tn_print_i32(int32_t v) { printf("%d", v); }
TN_LINK void tn_print_i64(int64_t v) { printf("%lld", (long long)v); }
TN_LINK void tn_print_u64(uint64_t v) { printf("%llu", (unsigned long long)v); }
TN_LINK void tn_print_f64(double v) { printf("%g", v); }
TN_LINK void tn_print_bool(uint8_t v) { printf("%s", v ? "true" : "false"); }
TN_LINK void* tn_alloc(int64_t size, int64_t align) {
    return tn_alloc_checked_aligned((size_t)(size > 0 ? size : 1), (size_t)(align > 0 ? align : 1));
}
TN_LINK void* tn_alloc_desc(int64_t size, int64_t align, void* desc) {
#ifdef TN_NO_GC
    (void)desc;
    return tn_alloc_checked_aligned((size_t)(size > 0 ? size : 1), (size_t)(align > 0 ? align : 1));
#else
    if (tn_current_region) return tn_alloc_checked_aligned((size_t)(size > 0 ? size : 1), (size_t)(align > 0 ? align : 1));
    return tn_gc_alloc_desc((size_t)(size > 0 ? size : 1), (size_t)(align > 0 ? align : 1), desc);
#endif
}
TN_LINK void tn_dealloc(void* p) {
#ifdef TN_NO_GC
    tn_system_free(p, 0);
#else
    (void)p;
#endif
}
/* Primitive strings are copyable. Their bytes may outlive the current
   region even when the string was built by a callee in that region. */
static char* tn_string_bytes(int64_t length) {
    size_t size = (size_t)(length > 0 ? length : 1);
#ifdef TN_NO_GC
    return (char*)tn_alloc_checked_desc(size, 8, &tn_desc_bytes);
#else
    return (char*)tn_gc_alloc_atomic(size, 8);
#endif
}
TN_LINK void tn_i64_to_str(tn_string* out, int64_t v) {
    char buf[24];
    int n = snprintf(buf, sizeof buf, "%lld", (long long)v);
    if (n < 0) n = 0;
    char* p = tn_string_bytes(n);
    if (n > 0) memcpy(p, buf, (size_t)n);
    out->ptr = p; out->len = n;
}
TN_LINK void tn_u64_to_str(tn_string* out, uint64_t v) {
    char buf[24];
    int n = snprintf(buf, sizeof buf, "%llu", (unsigned long long)v);
    if (n < 0) n = 0;
    char* p = tn_string_bytes(n);
    if (n > 0) memcpy(p, buf, (size_t)n);
    out->ptr = p; out->len = n;
}
TN_LINK void tn_bool_to_str(tn_string* out, uint8_t v) {
    const char* s = v ? "true" : "false";
    int64_t n = v ? 4 : 5;
    char* p = tn_string_bytes(n);
    memcpy(p, s, (size_t)n);
    out->ptr = p; out->len = n;
}
TN_LINK void tn_f64_to_str(tn_string* out, double v) {
    char buf[32];
    int n = snprintf(buf, sizeof buf, "%g", v);
    if (n < 0) n = 0;
    char* p = tn_string_bytes(n);
    if (n > 0) memcpy(p, buf, (size_t)n);
    out->ptr = p; out->len = n;
}
"#;

/// The host ICU adapter, linked when a program reaches DomainName.parse.
pub const IDNA_RUNTIME: &str = include_str!("net_idna.c");

pub const TOML_RUNTIME: &str = concat!(
    include_str!("../../../third_party/tomlc17/tomlc17.h"),
    "\n",
    include_str!("../../../third_party/tomlc17/tomlc17.c"),
    "\n",
    include_str!("toml_bridge.c"),
);

/// The LibYAML event parser, linked only when a program reads YAML.
pub fn yaml_runtime() -> &'static str {
    static SOURCE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    const SOURCE_FILES: &str = concat!(
        "#define YAML_DECLARE_STATIC 1\n",
        "#define YAML_VERSION_STRING \"0.2.7\"\n",
        "#define YAML_VERSION_MAJOR 0\n#define YAML_VERSION_MINOR 2\n#define YAML_VERSION_PATCH 7\n",
        include_str!("../../../third_party/libyaml/yaml.h"),
        "\n",
        include_str!("../../../third_party/libyaml/yaml_private.h"),
        "\n",
        include_str!("../../../third_party/libyaml/api.c"),
        "\n",
        include_str!("../../../third_party/libyaml/reader.c"),
        "\n",
        include_str!("../../../third_party/libyaml/scanner.c"),
        "\n",
        include_str!("../../../third_party/libyaml/parser.c"),
        "\n",
        include_str!("yaml_bridge.c"),
    );
    SOURCE.get_or_init(|| {
        let mut source = String::with_capacity(SOURCE_FILES.len());
        for line in SOURCE_FILES.lines() {
            if !matches!(line, "#include <yaml.h>" | "#include \"yaml_private.h\"") {
                source.push_str(line);
                source.push('\n');
            }
        }
        source
    })
}

/// The runtime fragment of `std.net` (Phase 51 section 2.24 and 2.25): a blocking bridge over BSD
/// sockets and Winsock. A separate object, linked only into a program that references a `tn_net_`
/// symbol; it needs `tn_gc_blocking_call`, `tn_cancel_wait_handle`, `tn_cancel_is_set` and
/// `tn_clock_monotonic_ns` from the runtime.
pub const NET_RUNTIME: &str = concat!(
    include_str!("net.c"),
    "\n",
    include_str!("net_happy.c"),
    "\n",
    include_str!("net_unix.c"),
    "\n",
    include_str!("net_pass.c"),
    "\n",
    include_str!("net_udp.c"),
    "\n",
    include_str!("net_split.c"),
    "\n",
    include_str!("net_dns.c"),
    "\n",
    include_str!("net_policy.c")
);

/// LLVM networking adds event leaves; legacy standalone bridge tests retain NET_RUNTIME.
pub const NET_ASYNC_RUNTIME: &str = concat!(
    "#ifndef _GNU_SOURCE\n#define _GNU_SOURCE 1\n#endif\n#define TN_NET_ASYNC_RUNTIME 1\n",
    include_str!("async_io.h"),
    "\n",
    include_str!("net.c"),
    "\n",
    include_str!("net_happy.c"),
    "\n",
    include_str!("net_unix.c"),
    "\n",
    include_str!("net_pass.c"),
    "\n",
    include_str!("net_udp.c"),
    "\n",
    include_str!("net_split.c"),
    "\n",
    include_str!("net_dns.c"),
    "\n",
    include_str!("net_policy.c"),
    "\n",
    include_str!("net_async.c")
);

/// Explicit DNS-only resolution adds the pinned c-ares channel owner lazily.
pub const NET_DNS_CARES_RUNTIME: &str = concat!(
    "#ifndef _GNU_SOURCE\n#define _GNU_SOURCE 1\n#endif\n#define TN_NET_ASYNC_RUNTIME 1\n#define TN_DNS_CARES_RUNTIME 1\n",
    include_str!("async_io.h"), "\n",
    include_str!("net.c"),
    "\n",
    include_str!("net_happy.c"),
    "\n",
    include_str!("net_unix.c"),
    "\n",
    include_str!("net_pass.c"), "\n",
    include_str!("net_udp.c"), "\n",
    include_str!("net_split.c"), "\n",
    include_str!("net_dns.c"), "\n",
    include_str!("net_policy.c"), "\n",
    include_str!("net_async.c"), "\n",
    include_str!("net_dns_cares.c"), "\n",
    include_str!("net_dns_http.c")
);

/// Linked only when a program reaches the operating system entropy source.
pub const RAND_RUNTIME: &str = include_str!("rand.c");

/// Phase 58 section 2.6: the embedded IANA zone tables and their evaluator, linked as their own object
/// only into a program that reaches a `tn_tz_*` entry.
pub const TZ_RUNTIME: &str = concat!(
    include_str!("tzdata_generated.c"),
    "\n",
    include_str!("tz.c")
);

/// Phase 59 section 2.4: the UCD 18.0.0 character-property tables and their lookups, linked as their own
/// object only into a program that reaches a `tn_uc_*` entry.
pub const UNICODE_RUNTIME: &str = concat!(
    include_str!("unicode_generated.c"),
    "
",
    include_str!("unicode.c"),
    "\n",
    include_str!("text_case_generated.c"),
    "\n",
    include_str!("text_case.c"),
    "\n",
    include_str!("text_similarity.c")
);

/// The regex interpreter is linked only into programs that reach a regex entry.
pub const HTTP_RUNTIME: &str = concat!(
    include_str!("http_client.c"),
    "\n",
    include_str!("http_url.c"),
    "\n",
    include_str!("http_server.c"),
    "\n",
    include_str!("websocket_client.c"),
    "\n",
    include_str!("websocket_server.c"),
    "\n",
    include_str!("http_cookie.c"),
    "\n",
    include_str!("../../../third_party/zlib/inflate.inc"),
    "\n",
    include_str!("http_decode.c")
);

pub const REGEX_RUNTIME: &str = concat!(
    include_str!("regex_unicode_generated.c"),
    "\n",
    include_str!("regex_names_generated.c"),
    "\n",
    include_str!("regex.c")
);

/// Unicode normalization and extended grapheme data are independent of the scalar properties.
pub const UNICODE_TEXT_RUNTIME: &str = concat!(
    include_str!("unicode_text_generated.c"),
    "\n",
    include_str!("unicode_text.c"),
    "\n",
    include_str!("locale_collation.c")
);

/// OpenSSL EVP operations, linked independently of the TLS pump.
pub const CRYPTO_RUNTIME: &str = concat!(
    include_str!("crypto_sodium.h"),
    "\n",
    include_str!("crypto.c"),
    "\n",
    include_str!("crypto_hash.c"),
    "\n",
    include_str!("crypto_kdf.c"),
    "\n",
    include_str!("crypto_password.c"),
    "\n",
    include_str!("crypto_keys.c"),
    "\n",
    include_str!("../../../third_party/blake3/blake3.inc"),
    "\n",
    include_str!("crypto_blake3.c"),
    "\n",
    include_str!("crypto_pq.c"),
    "\n",
    include_str!("crypto_stream.c")
);

pub const SODIUM_RUNTIME: &str = include_str!("../../../third_party/sodium/sodium.inc");

/// Archive uses its own zlib namespace so it can coexist with HTTP.
pub const ARCHIVE_RUNTIME: &str = concat!(
    "#ifndef _GNU_SOURCE\n#define _GNU_SOURCE 1\n#endif\n",
    include_str!("archive_prefix.inc"),
    "\n",
    include_str!("../../../third_party/zlib/inflate.inc"),
    "\n",
    include_str!("archive.c"),
    "\n",
    include_str!("archive_dispatch.c"),
    "\n",
    include_str!("zip_fs.c"),
    "\n",
    include_str!("zip.c"),
    "\n",
    include_str!("tar.c"),
    "\n",
    include_str!("fastlanes.c"),
    "\n",
    include_str!("alp.c"),
    "\n",
    include_str!("columns.c"),
    "\n",
    include_str!("fsst.c")
);

pub const BROTLI_COMMON: &str = include_str!("../../../third_party/brotli/common.inc");
pub const BROTLI_DECODER: &str = include_str!("../../../third_party/brotli/decoder.inc");
pub const BROTLI_ENCODER: &str = concat!(
    include_str!("../../../third_party/brotli/encoder.inc"),
    "\n",
    include_str!("archive_brotli.c")
);

pub const ZSTD_RUNTIME: &str = concat!(
    "#define TN_FRAME_ZSTD\n#include <stddef.h>\n",
    include_str!("../../../third_party/zstd/zstd.inc"),
    "\n",
    include_str!("archive_frame.c")
);

pub const LZ4_RUNTIME: &str = concat!(
    "#include <stddef.h>\n",
    include_str!("../../../third_party/lz4/lz4.inc"),
    "\n",
    include_str!("archive_frame.c")
);

/// The independently activated native TLS pump; the provider is built lazily by `link`.
pub const TLS_RUNTIME: &str = concat!(
    include_str!("tls_bridge.h"),
    "\n",
    include_str!("tls.c"),
    "\n",
    include_str!("tls_stream.c"),
    "\n",
    include_str!("tls_roots.c")
);

pub const HTTP2_RUNTIME: &str = concat!(
    include_str!("../../../third_party/nghttp2/nghttp2.inc"),
    "\n",
    include_str!("h2_event.h"),
    "\n",
    include_str!("http2.c"),
    "\n",
    include_str!("http2_server.c")
);
