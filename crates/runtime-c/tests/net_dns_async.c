/* Exercise the production DNS probes with an ABI leaf capture. The legacy
   harness interposes only OS lookup/allocation, retaining the actual pool. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE 1
#endif
#define TN_NET_ASYNC_RUNTIME 1
#include "../src/async_io.h"
#ifdef TN_DNS_REAL_CORE
/* The OS-interposition harness has small runtime stubs; keep them local to the
   DNS translation unit while linking the actual Task engine in the other one. */
#define tn_gc_blocking_call dns_test_gc_blocking_call
#define tn_cancel_wait_handle dns_test_cancel_wait_handle
#define tn_cancel_is_set dns_test_cancel_is_set
#define tn_clock_monotonic_ns dns_test_clock_monotonic_ns
#endif
#define main legacy_dns_main
#include "net_dns.c"
#undef main

#ifndef TN_DNS_REAL_CORE
typedef struct { tn_async_io_spec spec; void* state; tn_async_io_result result; } leaf;
uintptr_t tn_async_io_new(const tn_async_io_spec* spec, void* state) {
    leaf* l = calloc(1, sizeof *l); CHECK(l);
    l->spec = *spec; l->state = state; return (uintptr_t)l;
}
extern uintptr_t tn_net_async_resolve_task(const uint8_t*, int64_t, int64_t, int64_t, int64_t);
static leaf* task(const char* name, int64_t deadline, int64_t token) {
    return (leaf*)tn_net_async_resolve_task((const uint8_t*)name, strlen(name), 43210, deadline, token);
}
static int probe(leaf* l, uintptr_t* waitable) {
    int stopped = tn_net_stopped(l->spec.deadline_ns, l->spec.token);
    if (stopped) { l->result.value = -stopped; l->result.code = 0; return 1; }
    int64_t interest = 0;
    int ready = (int)l->spec.probe(l->state, &l->result, waitable, &interest);
    CHECK(ready || interest == 1); return ready;
}
static void dispose(leaf* l, int mode) { l->spec.destroy(l->state, mode); free(l); }
static void finish(leaf* l) {
    int64_t end = tn_clock_monotonic_ns() + 5000000000LL; uintptr_t w;
    while (!probe(l, &w)) { CHECK(tn_clock_monotonic_ns() < end); pause_ms(1); }
}
static int notice_ready(uintptr_t w) {
#ifdef _WIN32
    return WaitForSingleObject((HANDLE)w, 0) == WAIT_OBJECT_0;
#else
    struct pollfd fd = {(int)w, POLLIN, 0}; return poll(&fd, 1, 0) == 1 && (fd.revents & POLLIN);
#endif
}
static void errors(void) {
    leaf* a = task("again", -1, 0); leaf* b = task("memory", -1, 0);
    finish(a); finish(b);
    CHECK(a->result.value == -NE_OTHER && a->result.code == EAI_AGAIN);
    CHECK(b->result.value == -NE_OTHER && b->result.code == ENOMEM);
    dispose(b, 2); dispose(a, 1);
    a = task("bad name", -1, 0); finish(a); CHECK(a->result.value == -NE_INVALID); dispose(a, 2);
    a = task("ok", 0, 0); finish(a); CHECK(a->result.value == -NE_TIMEDOUT); dispose(a, 2);
    int cancelled = 1;
    a = task("ok", -1, (int64_t)(intptr_t)&cancelled); finish(a);
    CHECK(a->result.value == -NE_CANCELLED); dispose(a, 2);
    a = task("bad name", 0, (int64_t)(intptr_t)&cancelled); finish(a);
    CHECK(a->result.value == -NE_INVALID); dispose(a, 2);
    STORE(fail_alloc, 1);
    a = task("ok", -1, 0); finish(a);
    CHECK(a->result.value == -NE_OTHER && a->result.code == ENOMEM); dispose(a, 2);
    STORE(fail_alloc, 0);
    a = task("ok", -1, 0); STORE(fail_alloc, 1); finish(a);
    CHECK(a->result.value == -NE_OTHER && a->result.code == ENOMEM); dispose(a, 1);
    STORE(fail_alloc, 0);
    a = task("ok", -1, 0); STORE(fail_notice, 1); finish(a);
    CHECK(a->result.value == -NE_OTHER && a->result.code == ENOMEM); dispose(a, 1);
    STORE(fail_notice, 0);
    /* A completed success losing to cancellation must still release its result. */
    cancelled = 0; a = task("ok", -1, (int64_t)(intptr_t)&cancelled);
    uintptr_t w; CHECK(!probe(a, &w));
    int64_t end = tn_clock_monotonic_ns() + 5000000000LL;
    while (!notice_ready(w)) { CHECK(tn_clock_monotonic_ns() < end); pause_ms(1); }
    cancelled = 1; finish(a); CHECK(a->result.value == -NE_CANCELLED); dispose(a, 2);
    await_value(&allocations, 1); await_value(&notices, 1);
    await_value(&native_results, 0);
}
static void admission(void) {
    leaf* leaves[24]; uintptr_t waits[24]; int tokens[24] = {0};
    char name[] = "hold";
    char pending_name[] = "again";
    for (int i = 0; i < 24; i++) {
        const char* input = i == 23 ? pending_name : name;
        leaves[i] = (leaf*)tn_net_async_resolve_task((const uint8_t*)input, strlen(input), 43210, -1,
            (int64_t)(intptr_t)&tokens[i]);
        CHECK(!probe(leaves[i], &waits[i]));
        if (i < 4) await_value(&entered, i + 1);
    }
    memset(name, 'x', 4); /* Pending admissions must own their original input. */
    memset(pending_name, 'x', 5);
    CHECK(LOAD(thread_calls) == 4 && LOAD(calls) == 4);
    CHECK(LOAD(notices) == 21); /* pool + 4 active + 16 queued, no overflow jobs */
    CHECK(waits[20] == waits[21] && waits[21] == waits[22]);
    CHECK(!notice_ready(waits[20]));
    dispose(leaves[0], 0); leaves[0] = 0; /* active abandonment */
    dispose(leaves[4], 0); leaves[4] = 0; /* queued removal creates capacity */
    CHECK(notice_ready(waits[20]));
    CHECK(!probe(leaves[20], &waits[20]));
    CHECK(waits[20] != waits[21]); /* capacity -> own completion notice */
    CHECK(!notice_ready(waits[21]));
    tokens[1] = 1; /* cancel active without releasing/replacing its worker */
    finish(leaves[1]); CHECK(leaves[1]->result.value == -NE_CANCELLED);
    dispose(leaves[1], 2); leaves[1] = 0;
    tokens[21] = 1;
    finish(leaves[21]); CHECK(leaves[21]->result.value == -NE_CANCELLED);
    dispose(leaves[21], 2); leaves[21] = 0;
    dispose(leaves[22], 0); leaves[22] = 0; /* unadmitted drop allocates no job */
    leaf* expired = task("hold", tn_clock_monotonic_ns() + 1000000, 0);
    uintptr_t w; CHECK(!probe(expired, &w)); pause_ms(3); finish(expired);
    CHECK(expired->result.value == -NE_TIMEDOUT); dispose(expired, 2);
    tokens[5] = 1; /* cancel queued and remove it before lookup */
    finish(leaves[5]); CHECK(leaves[5]->result.value == -NE_CANCELLED);
    dispose(leaves[5], 2); leaves[5] = 0;
    CHECK(!probe(leaves[23], &waits[23]));
    STORE(release_lookup, 1);
    for (int i = 0; i < 24; i++) if (leaves[i]) {
        finish(leaves[i]);
        if (i == 23) {
            CHECK(leaves[i]->result.value == -NE_OTHER && leaves[i]->result.code == EAI_AGAIN);
            dispose(leaves[i], 2); continue;
        }
        CHECK(leaves[i]->result.value > 0);
        if (i % 2) {
            int64_t h = leaves[i]->result.value; dispose(leaves[i], 2);
            CHECK(tn_net_resolve_len(h) == 2); CHECK(tn_net_resolve_close(h) == 0);
        } else dispose(leaves[i], 1); /* ready but untaken */
    }
    await_value(&native_results, 0); await_value(&allocations, 1); await_value(&notices, 1);
    CHECK(LOAD(thread_calls) == 4);
}
int main(int argc, char** argv) {
    CHECK(argc == 2);
    if (!strcmp(argv[1], "real")) {
        leaf* l = task("localhost", -1, 0); finish(l); CHECK(l->result.value > 0);
        CHECK(tn_net_resolve_len(l->result.value) > 0); dispose(l, 1);
        await_value(&allocations, 1); await_value(&notices, 1);
    } else { admission(); errors(); }
    puts("async DNS ownership/admission passed"); return 0;
}
#endif
