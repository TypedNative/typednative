#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
static int started, finished, destroyed[3], nested_done;
static uintptr_t self_handle;
typedef struct state { int pc; uintptr_t scope; } state;
static void destroy(void* data, void* output, int64_t mode) {
    (void)data; (void)output;
    assert(mode >= 0 && mode <= 2);
    destroyed[mode]++;
}
static int64_t resume(void* data, void* output) {
    state* s = data;
    if (!s->pc++) { started++; return 0; }
    finished++;
    *(int64_t*)output = 42;
    return 1;
}
static tn_async_spec spec = {sizeof(state), 64, sizeof(int64_t), 32, 0, 0, resume, destroy};
static int64_t reenter(void* data, void* output) {
    (void)data; (void)output;
    tn_async_run(self_handle);
    return 1;
}
static int64_t deep_resume(void* data, void* output) {
    state* s = data;
    int64_t value = 0;
    if (s->pc) {
        tn_async_spec child_spec = spec; child_spec.resume = deep_resume;
        uintptr_t child = tn_async_new(&child_spec);
        ((state*)tn_async_data(child))->pc = s->pc - 1;
        tn_async_run(child);
        value = *(int64_t*)tn_async_take(child);
        tn_async_release(child);
    }
    *(int64_t*)output = value + 1;
    return 1;
}
static int64_t spawn_after_close(void* data, void* output) {
    (void)data; (void)output;
    tn_async_spawn(tn_async_yield_task());
    return 1;
}
static int64_t nested(void* data, void* output) {
    state* s = data;
    (void)output;
    if (!s->pc++) {
        s->scope = tn_async_scope_enter();
        tn_async_spawn(tn_async_new(&spec));
        return 0;
    }
    /* The scope entered on the preceding poll must be restored here. */
    tn_async_scope_leave(s->scope);
    uintptr_t y = tn_async_yield_task();
    tn_async_run(y); /* Same queue, never reenters this callback. */
    tn_async_release(y);
    nested_done++;
    return 1;
}
#ifndef TN_NO_GC
static void packed_trace(void* payload, size_t size, void (*mark)(void*)) {
    assert(size == sizeof(void*) + 1);
    mark((char*)payload + 1);
}
static tn_typedesc packed_desc = {sizeof(void*) + 1, 1, packed_trace, 0};
static int64_t roots_resume(void* data, void* output) {
    (void)data; (void)output;
    unsigned char* state = data;
    if (!*state) { *state = 1; return 0; }
    return 1;
}
static void roots_destroy(void* data, void* output, int64_t mode) {
    (void)mode;
    tn_gc_collect(); /* Root lock must not be held around Drop. */
    assert(tn_gc_object_count() == 2);
    void* p; memcpy(&p, (char*)data + 1, sizeof(p));
    assert(*(int64_t*)p == 1234567);
    memcpy(&p, (char*)output + 1, sizeof(p));
    assert(*(int64_t*)p == 7654321);
}
static void collect_destroy(void* data, void* output, int64_t mode) {
    (void)data; (void)output; (void)mode;
    tn_gc_collect();
    assert(tn_gc_object_count() == 2);
}
static void roots(void) {
    /* No stack is registered: the only traced references are owned roots. */
    tn_async_spec r = {sizeof(void*) + 1, 1, sizeof(void*) + 1, 1,
        &packed_desc, &packed_desc, roots_resume, roots_destroy};
    uintptr_t h;
    void* p;
    for (int mode = 0; mode < 3; mode++) {
        h = tn_async_new(&r);
        p = tn_gc_alloc_desc(sizeof(int64_t), 8, 0);
        *(int64_t*)p = 1234567;
        memcpy((char*)tn_async_data(h) + 1, &p, sizeof(p));
        p = tn_gc_alloc_desc(sizeof(int64_t), 8, 0);
        *(int64_t*)p = 7654321;
        memcpy((char*)tn_async_output(h) + 1, &p, sizeof(p));
        assert(!tn_async_step(h));
        tn_gc_collect();
        assert(tn_gc_object_count() == 2);
        uintptr_t scope = tn_async_scope_enter();
        tn_async_spec sibling = spec; sibling.destroy = collect_destroy;
        tn_async_spawn(tn_async_new(&sibling));
        tn_async_scope_leave(scope); /* Sibling Drop collects while h is suspended. */
        if (mode) tn_async_run(h);
        if (mode == 2) {
            void* slot = tn_async_take(h);
            memcpy(&p, (char*)slot + 1, sizeof(p));
            assert(*(int64_t*)p == 7654321);
        }
        tn_async_release(h);
        tn_gc_collect();
        assert(tn_gc_object_count() == 0);
    }
    /* Null descriptors use the canonical conservative scan. */
    r.data_size = sizeof(void*); r.output_size = 0;
    r.data_desc = 0; r.output_desc = 0; r.destroy = destroy;
    h = tn_async_new(&r);
    p = tn_gc_alloc_desc(sizeof(int64_t), 8, 0);
    memcpy(tn_async_data(h), &p, sizeof(p));
    tn_gc_collect();
    assert(tn_gc_object_count() == 1);
    tn_async_release(h);
    tn_gc_collect();
    assert(tn_gc_object_count() == 0);
}
#endif
int main(int argc, char** argv) {
    const char* mode = argc > 1 ? argv[1] : "ok";
    if (!strcmp(mode, "bad-align")) { spec.data_align = 3; tn_async_new(&spec); return 1; }
    if (!strcmp(mode, "overflow")) { spec.data_size = UINTPTR_MAX; tn_async_new(&spec); return 1; }
    if (!strcmp(mode, "spawn-closed")) {
        uintptr_t s = tn_async_scope_enter();
        spec.resume = spawn_after_close;
        uintptr_t t = tn_async_new(&spec);
        tn_async_scope_leave(s);
        tn_async_run(t);
        return 1;
    }
    uintptr_t h = tn_async_new(&spec);
    if (!strcmp(mode, "reentrant")) {
        tn_async_release(h); spec.resume = reenter; self_handle = tn_async_new(&spec);
        tn_async_run(self_handle); return 1;
    }
    if (!strcmp(mode, "take-pending")) { tn_async_take(h); return 1; }
    if (!strcmp(mode, "take-twice")) { tn_async_run(h); tn_async_take(h); tn_async_take(h); return 1; }
    if (!strcmp(mode, "spawn-outside")) { tn_async_spawn(h); return 1; }
    if (!strcmp(mode, "release-owned")) { tn_async_scope_enter(); tn_async_spawn(h); tn_async_release(h); return 1; }
    assert(!started && !finished);
    assert((uintptr_t)tn_async_data(h) % 64 == 0);
    assert((uintptr_t)tn_async_output(h) % 32 == 0);
    for (size_t i = 0; i < sizeof(state); i++) assert(!((unsigned char*)tn_async_data(h))[i]);
    tn_async_release(h); assert(destroyed[0] == 1 && !started);
    h = tn_async_new(&spec); assert(!tn_async_step(h));
    tn_async_release(h); assert(destroyed[0] == 2 && !finished);
    h = tn_async_new(&spec); tn_async_run(h);
    assert(tn_async_step(h) == 1); /* Ready observation must not resume twice. */
    assert(finished == 1); tn_async_release(h); assert(destroyed[1] == 1);
    h = tn_async_new(&spec); tn_async_run(h);
    assert(*(int64_t*)tn_async_take(h) == 42);
    tn_async_release(h); assert(destroyed[2] == 1);
    int drops_before = destroyed[1];
    /* Pre-completed spawn transfers cleanup to the scope join. */
    uintptr_t ready_scope = tn_async_scope_enter();
    h = tn_async_new(&spec); tn_async_run(h);
    tn_async_spawn(h);
    assert(destroyed[1] == drops_before);
    tn_async_scope_leave(ready_scope);
    assert(destroyed[1] == drops_before + 1);
    int before = finished; int started_before = started;
    uintptr_t scope = tn_async_scope_enter();
    for (int i = 0; i < 100; i++) tn_async_spawn(tn_async_new(&spec));
    assert(finished == before); /* Spawn is cold. */
    h = tn_async_yield_task(); tn_async_run(h); tn_async_release(h);
    assert(started > started_before); /* Yield offers a sibling a turn; no FIFO contract. */
    tn_async_spec n = spec; n.resume = nested;
    tn_async_spawn(tn_async_new(&n));
    uintptr_t inner = tn_async_scope_enter();
    tn_async_spawn(tn_async_new(&n));
    tn_async_scope_leave(inner); /* Drives outer-scope siblings too. */
    tn_async_scope_leave(scope);
    assert(nested_done == 2 && finished == before + 102);
    scope = tn_async_scope_enter();
    h = tn_async_new(&spec);
    tn_async_scope_leave(scope);
    tn_async_run(h); tn_async_release(h); /* Cold task outlives creation scope. */
    tn_async_spec deep = spec; deep.resume = deep_resume;
    h = tn_async_new(&deep); ((state*)tn_async_data(h))->pc = 63;
    tn_async_run(h); assert(*(int64_t*)tn_async_take(h) == 64); tn_async_release(h);
    for (int i = 0; i < 1000; i++) tn_async_scope_leave(tn_async_scope_enter());
#ifndef TN_NO_GC
    roots();
#else
    assert(tn_alloc_count() == tn_free_count());
#endif
    puts("async lifecycle, scopes, roots and allocation balance passed");
    return 0;
}
