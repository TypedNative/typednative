/* atexit runs after TypedNative main's deterministic drops. Raw libc allocations
   for process metadata, collector indexes, etc. are outside the system-owner domain. */
static void ecs_diag_report(void) {
    uint64_t objects = 0, bytes = 0;
#ifndef TN_NO_GC
    objects = (uint64_t)tn_gc_object_count();
    bytes = (uint64_t)atomic_load_explicit(&tn_gc_bytes, memory_order_relaxed);
#endif
#define FIELD(name) printf("\"" #name "\":%llu,", (unsigned long long)ecs_stats.name)
    printf("ecs_diag {");
    FIELD(gc_allocs); FIELD(gc_alloc_bytes); FIELD(gc_atomic_allocs); FIELD(gc_atomic_bytes);
    FIELD(system_allocs); FIELD(system_alloc_bytes); FIELD(system_frees); FIELD(region_allocs);
    FIELD(default_requests); FIELD(default_atomic_requests);
    FIELD(collections); FIELD(collection_ns); FIELD(max_collection_ns);
    FIELD(swept_objects); FIELD(swept_bytes); FIELD(peak_gc_bytes);
    FIELD(atomic_visited_bytes); FIELD(precise_payload_bytes); FIELD(conservative_payload_bytes);
    FIELD(conservative_scan_bytes);
    printf("\"global_allocs\":%llu,\"global_frees\":%llu,",
           (unsigned long long)tn_alloc_count(), (unsigned long long)tn_free_count());
    printf("\"gc_live_objects\":%llu,\"gc_live_bytes\":%llu}\n",
           (unsigned long long)objects, (unsigned long long)bytes);
#undef FIELD
}
