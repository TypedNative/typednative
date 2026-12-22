#ifndef _WIN32
#include <poll.h>
#endif
static int cancelled_event(int64_t event) {
#ifdef _WIN32
    return WaitForSingleObject((HANDLE)(intptr_t)event, 0) == WAIT_OBJECT_0;
#else
    struct pollfd p = {(int)event, POLLIN, 0};
    return poll(&p, 1, 0) == 1 && (p.revents & POLLIN);
#endif
}

static void park(void *env, uintptr_t request) {
    void *worker = *(void **)env;
    // Exercise notification before wait without relying on scheduling.
    tn_blocking_worker_notify(worker);
    tn_blocking_worker_wait(worker);
    __atomic_store_n((uintptr_t *)request, 1, __ATOMIC_RELEASE);
}

static int check_events(void) {
    for (int signaled = 0; signaled <= 1; ++signaled) {
        for (int early = 0; early <= 1; ++early) {
            int64_t token = tn_cancel_new(signaled);
            if (early) tn_cancel_signal(token);
            int64_t handle = tn_cancel_observe(token);
            if (!handle || handle != tn_cancel_observe(token)) return 3;
            if (cancelled_event(handle) != early) return 4;
            tn_cancel_signal(token);
            if (!cancelled_event(handle)) return 5;
            tn_cancel_release(token);
        }
    }
    void *slot = NULL;
    uintptr_t done = 0;
    if (!tn_blocking_worker_submit(&slot, park, &slot, (uintptr_t)&done)) return 6;
    while (!__atomic_load_n(&done, __ATOMIC_ACQUIRE)) {}
    tn_blocking_worker_join(slot);
    return 0;
}

static _Thread_local uintptr_t sequence;
static void dispatch(void *env, uintptr_t request) {
#ifndef TN_NO_GC
    if (!tn_gc_self || tn_gc_self->blocked) abort();
#endif
    if (++sequence != request) abort();
    __atomic_store_n((uintptr_t *)env, request, __ATOMIC_RELEASE);
}

int main(void) {
#ifndef TN_NO_GC
    char marker = 0;
    tn_gc_init(&marker);
#endif
    int error = check_events();
    if (error) return error;
    void *slots[2] = {0};
    uintptr_t done[2] = {0};
    for (uintptr_t n = 1; n <= 1024; ++n) {
        for (int i = 0; i < 2; ++i) {
            if (!tn_blocking_worker_submit(&slots[i], dispatch, &done[i], n)) return 1;
        }
        if (n == 1024) break;
        for (int i = 0; i < 2; ++i) {
            while (__atomic_load_n(&done[i], __ATOMIC_ACQUIRE) != n) {}
        }
#ifndef TN_NO_GC
        if (n == 1) {
            // Neither idle worker should be in the root scan.
            int idle = 0;
            while (!idle) {
                tn_gc_lock(&tn_gc_reg_lock);
                idle = tn_gc_threads == tn_gc_self && !tn_gc_self->next;
                tn_gc_unlock(&tn_gc_reg_lock);
            }
            tn_gc_collect();
        }
        if (n % 16 == 0) tn_gc_collect();
#endif
    }
    for (int i = 0; i < 2; ++i) {
        tn_blocking_worker_join(slots[i]);
        if (done[i] != 1024) return 2;
    }
#ifndef TN_NO_GC
    if (tn_gc_threads != tn_gc_self || tn_gc_self->next) return 7;
#endif
    return 0;
}
