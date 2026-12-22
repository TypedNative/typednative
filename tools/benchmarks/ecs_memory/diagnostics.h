/* Inserted into a generated runtime COPY, never into the production runtime.
   Single-mutator ECS probe only: counters intentionally avoid locks/atomics.
   Timings from this observer are diagnostic, not the headline speed comparison. */
#include <stdint.h>
#include <windows.h>
static struct {
    uint64_t gc_allocs, gc_alloc_bytes, gc_atomic_allocs, gc_atomic_bytes;
    uint64_t system_allocs, system_alloc_bytes, system_frees, region_allocs;
    uint64_t default_requests, default_atomic_requests;
    uint64_t collections, collection_ns, max_collection_ns;
    uint64_t swept_objects, swept_bytes, peak_gc_bytes;
    uint64_t atomic_visited_bytes, precise_payload_bytes, conservative_payload_bytes;
    uint64_t conservative_scan_bytes;
} ecs_stats;
static void tn_trace_none(void*, size_t, void (*)(void*));
static void ecs_diag_report(void);
static uint64_t ecs_clock_ns(void) {
    LARGE_INTEGER ticks, freq;
    QueryPerformanceCounter(&ticks);
    QueryPerformanceFrequency(&freq);
    return (uint64_t)((long double)ticks.QuadPart * 1000000000.0L / freq.QuadPart);
}
