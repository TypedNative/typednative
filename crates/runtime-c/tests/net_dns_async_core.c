#define TN_DNS_REAL_CORE 1
#include "net_dns_async.c"
#include "../src/async_runtime.h"

static uintptr_t core_task(const char* name) {
    return tn_net_async_resolve_task((const uint8_t*)name, strlen(name), 43210, -1, 0);
}
#ifndef NET_DNS_REAL
static THREAD_FN release_later(void* unused) { (void)unused; pause_ms(20); STORE(release_lookup, 1); THREAD_END; }
#endif

void dns_async_core_suite(void) {
    uintptr_t unstarted = core_task("hold");
    tn_async_release(unstarted);
    CHECK(LOAD(allocations) == 0 && LOAD(notices) == 0 && LOAD(thread_calls) == 0);
#ifdef NET_DNS_REAL
    uintptr_t task = core_task("localhost");
    tn_async_run(task);
    tn_async_io_result result = *(tn_async_io_result*)tn_async_take(task);
    tn_async_release(task);
    CHECK(result.value > 0 && tn_net_resolve_len(result.value) > 0);
    tn_net_resolve_close(result.value);
#else
    uintptr_t tasks[24];
    for (int i = 0; i < 24; i++) {
        tasks[i] = core_task("hold"); CHECK(!tn_async_step(tasks[i]));
        if (i < 4) await_value(&entered, i + 1);
    }
    CHECK(LOAD(notices) == 21 && LOAD(thread_calls) == 4);
    tn_async_release(tasks[0]); tasks[0] = 0;
    tn_async_release(tasks[4]); tasks[4] = 0;
    /* The actual Windows reactor disarms the capacity wait and arms the new
       completion wait here; neither notice may be destroyed during that swap. */
    tn_async_io_harvest(0);
    tn_async_release(tasks[22]); tasks[22] = 0;
    tn_async_release(tasks[23]); tasks[23] = 0;
    thread releaser; start(&releaser, release_later, 0);
    tn_async_run(tasks[20]);
    join(releaser);
    for (int i = 0; i < 24; i++) if (tasks[i]) {
        tn_async_run(tasks[i]);
        if (i % 2) {
            tn_async_io_result result = *(tn_async_io_result*)tn_async_take(tasks[i]);
            tn_async_release(tasks[i]);
            CHECK(result.value > 0 && tn_net_resolve_len(result.value) == 2);
            tn_net_resolve_close(result.value);
        } else tn_async_release(tasks[i]); /* mode1: completed result not taken */
    }
    uintptr_t a = core_task("again"), b = core_task("memory");
    tn_async_run(a); tn_async_run(b);
    tn_async_io_result ar = *(tn_async_io_result*)tn_async_take(a);
    tn_async_io_result br = *(tn_async_io_result*)tn_async_take(b);
    CHECK(ar.value == -NE_OTHER && ar.code == EAI_AGAIN);
    CHECK(br.value == -NE_OTHER && br.code == ENOMEM);
    tn_async_release(a); tn_async_release(b);
    await_value(&native_results, 0);
#endif
    await_value(&allocations, 1); await_value(&notices, 1);
    CHECK(LOAD(thread_calls) == 4);
}
