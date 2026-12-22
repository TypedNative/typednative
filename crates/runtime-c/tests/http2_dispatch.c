// Isolate thread lifecycle from TLS, the HTTP pump and client latency.
static uintptr_t completed;
static void signal_done(void *env, uintptr_t n) {
    __atomic_store_n((uintptr_t *)env, n, __ATOMIC_RELEASE);
}
static void *once(void *arg) {
    char marker = 0;
    tn_gc_thread_enter(&marker);
    signal_done(&completed, (uintptr_t)arg);
    tn_gc_thread_exit();
    return NULL;
}

int main(void) {
#ifndef TN_NO_GC
    char marker = 0;
    tn_gc_init(&marker);
#endif
    LARGE_INTEGER freq, begin, end;
    QueryPerformanceFrequency(&freq);
    for (int round = 0; round < 6; ++round) {
        for (int pool = 0; pool < 2; ++pool) {
            void *worker = NULL;
            completed = 0;
            QueryPerformanceCounter(&begin);
            for (uintptr_t n = 1; n <= 256; ++n) {
                if (pool) {
                    if (!tn_blocking_worker_submit(&worker, signal_done, &completed, n)) return 1;
                } else {
                    if (!tn_host_spawn(once, (void *)n, &worker)) return 2;
                    TN_GC_BLOCKING(tn_host_join(worker));
                }
                while (__atomic_load_n(&completed, __ATOMIC_ACQUIRE) != n) {}
            }
            if (pool) tn_blocking_worker_join(worker);
            QueryPerformanceCounter(&end);
            if (round) printf("dispatch %d %.3f\n", pool,
                (end.QuadPart - begin.QuadPart) * 1e6 / (freq.QuadPart * 256.0));
        }
    }
    return 0;
}
