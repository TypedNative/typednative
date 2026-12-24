/* Phase 53 section 2.25: unloading a library that still holds host objects, and the
   two release policies. The host loads the shared library with the platform loader
   (it links no TypedNative runtime), hands it host-implemented `Sink` objects by `move`
   and checks when the host `release` runs. argv: library path, scenario. Prints
   `key=value` lines and returns 0 when every check holds, else a nonzero code and
   `FAIL <line>`. Scenarios:
     shutdown_unload        owned policy; shutdown releases newest first, then unload
     unload_without_shutdown owned policy; unload without shutdown releases nothing, cleanly
     exit_with_pending      the process ends with a held object and the library loaded
     reload                 unload and load again: fresh state, default policy
     policies               deferred (collector decides) against owned (never swept)
     reentrant              a host release that calls back into the library
     threads                host threads hand objects over; shutdown runs on another thread */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if defined(_WIN32)
#include <windows.h>
#define LOADLIB(p) ((void*)LoadLibraryA(p))
#define SYM(h, n) ((void*)GetProcAddress((HMODULE)(h), (n)))
#define UNLOAD(h) FreeLibrary((HMODULE)(h))
typedef HANDLE host_thread;
#define THREAD_FN(name) static DWORD WINAPI name(LPVOID arg)
#define THREAD_RET return 0
static host_thread thread_start(DWORD(WINAPI* f)(LPVOID), void* arg) { return CreateThread(0, 0, f, arg, 0, 0); }
static void thread_join(host_thread t) { WaitForSingleObject(t, INFINITE); CloseHandle(t); }
#else
#include <dlfcn.h>
#include <pthread.h>
#define LOADLIB(p) dlopen((p), RTLD_NOW | RTLD_LOCAL)
#define SYM(h, n) dlsym((h), (n))
#define UNLOAD(h) (dlclose(h) == 0)
typedef pthread_t host_thread;
#define THREAD_FN(name) static void* name(void* arg)
#define THREAD_RET return 0
static host_thread thread_start(void* (*f)(void*), void* arg) { pthread_t t; pthread_create(&t, 0, f, arg); return t; }
static void thread_join(host_thread t) { pthread_join(t, 0); }
#endif

#define CHECK(cond, code)                                  \
    do {                                                   \
        if (!(cond)) {                                     \
            printf("FAIL %d: %s\n", __LINE__, #cond);      \
            fflush(stdout);                                \
            return (code);                                 \
        }                                                  \
    } while (0)

typedef struct { void* ctx; void** vt; } Handle;

typedef struct {
    int id;
    int released;
    int total;
} HostSink;

static int releases, double_release, order_n;
static int order[256];
static void (*on_release)(HostSink*) = 0;

static int sink_put(void* c, int v) { HostSink* s = (HostSink*)c; s->total += v; return s->total; }
static void sink_drop(void* c) { (void)c; }
static void sink_release(void* c) {
    HostSink* s = (HostSink*)c;
    if (__atomic_fetch_add(&s->released, 1, __ATOMIC_SEQ_CST) != 0) __atomic_fetch_add(&double_release, 1, __ATOMIC_SEQ_CST);
    int i = __atomic_fetch_add(&order_n, 1, __ATOMIC_SEQ_CST);
    if (i < 256) order[i] = s->id;
    __atomic_fetch_add(&releases, 1, __ATOMIC_SEQ_CST);
    if (on_release) on_release(s);
}
static void* sink_vt[3] = { (void*)sink_drop, (void*)sink_put, (void*)sink_release };

typedef struct {
    void* lib;
    void (*make_keeper)(Handle*);
    int (*sink_scope)(const Handle*, int);
    void (*keeper_keep)(const Handle*, const Handle*);
    int (*keeper_put)(const Handle*, int);
    void (*keeper_release)(const Handle*);
    void (*keeper_forget)(const Handle*);
    int (*pressure)(int);
    void (*shutdown)(void);
    void (*drain)(void);
    int (*set_policy)(int);
    long long (*pending)(void);
} Api;

static int bind_api(Api* a, const char* path) {
    memset(a, 0, sizeof *a);
    a->lib = LOADLIB(path);
    if (!a->lib) return 0;
#define B(field, name) (*(void**)&a->field) = SYM(a->lib, name); if (!a->field) return 0
    B(make_keeper, "tn_public.demo.logic.1.make_keeper");
    B(sink_scope, "tn_public.demo.logic.1.sink_scope");
    B(keeper_keep, "tn_public.demo.logic.1.keeper_keep");
    B(keeper_put, "tn_public.demo.logic.1.keeper_put");
    B(keeper_release, "tn_public.demo.logic.1.keeper_release");
    B(keeper_forget, "tn_public.demo.logic.1.keeper_forget");
    B(pressure, "tn_public.demo.logic.1.pressure");
    B(shutdown, "tn_public_shutdown_v1");
    B(drain, "tn_public_drain_leaks_v1");
    B(set_policy, "tn_public_set_policy_v1");
    B(pending, "tn_public_pending_v1");
#undef B
    return 1;
}

#define HANDLE_OF(s) ((Handle){ &(s), sink_vt })
#define DROP(h) ((void (*)(void*))(h).vt[0])((h).ctx)

static void reset_counters(void) {
    releases = 0;
    double_release = 0;
    order_n = 0;
}

static int scenario_shutdown_unload(const char* path) {
    Api api;
    CHECK(bind_api(&api, path), 10);
    CHECK(api.set_policy(1) == 0, 11);
    Handle k;
    api.make_keeper(&k);
    HostSink a = { 1, 0, 0 }, b = { 2, 0, 0 }, c = { 3, 0, 0 };
    Handle ha = HANDLE_OF(a), hb = HANDLE_OF(b), hc = HANDLE_OF(c);
    api.keeper_keep(&k, &ha);
    api.keeper_keep(&k, &hb);
    api.keeper_keep(&k, &hc);
    CHECK(releases == 0, 12);
    CHECK(api.pending() == 3, 13);
    CHECK(api.keeper_put(&k, 5) == 5, 14);
    api.shutdown();
    CHECK(releases == 3, 15);
    CHECK(order[0] == 3 && order[1] == 2 && order[2] == 1, 16);
    CHECK(api.pending() == 0, 17);
    api.shutdown();
    CHECK(releases == 3 && double_release == 0, 18);
    DROP(k);
    CHECK(UNLOAD(api.lib), 19);
    printf("shutdown_unload releases=%d order=%d,%d,%d\n", releases, order[0], order[1], order[2]);
    return 0;
}

static int scenario_unload_without_shutdown(const char* path) {
    Api api;
    CHECK(bind_api(&api, path), 20);
    CHECK(api.set_policy(1) == 0, 21);
    Handle k;
    api.make_keeper(&k);
    HostSink a = { 1, 0, 0 };
    Handle ha = HANDLE_OF(a);
    api.keeper_keep(&k, &ha);
    CHECK(api.pending() == 1, 22);
    /* No shutdown: the library installs no detach hook (the loader lock forbids running
       host code there), so the object is not released and the unload is clean. */
    CHECK(UNLOAD(api.lib), 23);
    CHECK(releases == 0 && double_release == 0, 24);
    printf("unload_without_shutdown releases=%d\n", releases);
    return 0;
}

static int scenario_exit_with_pending(const char* path) {
    Api api;
    CHECK(bind_api(&api, path), 30);
    Handle k;
    api.make_keeper(&k);
    HostSink a = { 1, 0, 0 };
    Handle ha = HANDLE_OF(a);
    api.keeper_keep(&k, &ha);
    CHECK(releases == 0, 31);
    printf("exit_with_pending releases=%d\n", releases);
    fflush(stdout);
    return 0;
}

static int scenario_reload(const char* path) {
    for (int round = 0; round < 3; round++) {
        Api api;
        CHECK(bind_api(&api, path), 40);
        /* A fresh load starts in the default (deferred) policy with nothing pending. */
        CHECK(api.set_policy(1) == 0, 41);
        CHECK(api.pending() == 0, 42);
        Handle k;
        api.make_keeper(&k);
        HostSink a = { 10 + round, 0, 0 }, b = { 20 + round, 0, 0 };
        Handle ha = HANDLE_OF(a), hb = HANDLE_OF(b);
        api.keeper_keep(&k, &ha);
        api.keeper_keep(&k, &hb);
        CHECK(api.pending() == 2, 43);
        api.shutdown();
        CHECK(releases == 2 * (round + 1), 44);
        DROP(k);
        CHECK(UNLOAD(api.lib), 45);
    }
    CHECK(double_release == 0, 46);
    printf("reload releases=%d\n", releases);
    return 0;
}

/* The collector scans the library's frames from the thunk's frame down. Stale words left
   by an earlier call can look like a pointer to the proxy, so the collecting call is made
   from a deeper host frame: its scanned window starts below the stale region. */
static __attribute__((noinline)) int deep_pressure(Api* a, int n, int depth) {
    volatile char pad[2048];
    memset((void*)pad, 0, sizeof pad);
    if (depth > 0) return deep_pressure(a, n, depth - 1) + pad[0];
    return a->pressure(n);
}

static int scenario_policies(const char* path) {
    Api api;
    CHECK(bind_api(&api, path), 50);
    Handle k;
    api.make_keeper(&k);
    /* Deferred: the collector decides. The queued release is observable only after a
       sweep, and the host release runs when the host drains, never inside the sweep. */
    CHECK(api.set_policy(0) == 0, 51);
    HostSink a = { 1, 0, 0 };
    Handle ha = HANDLE_OF(a);
    api.keeper_keep(&k, &ha);
    api.keeper_forget(&k);
    int rounds = 0;
    while (api.pending() == 0 && rounds < 2000) {
        deep_pressure(&api, 20000, 24);
        rounds++;
    }
    CHECK(api.pending() == 1, 52);
    CHECK(releases == 0, 53);
    api.drain();
    CHECK(releases == 1 && a.released == 1, 54);
    CHECK(api.pending() == 0, 55);
    /* Owned: the object is pinned. No amount of collection reclaims it; only the
       library's release or the shutdown gives it back, and the order is known. */
    CHECK(api.set_policy(1) == 0, 56);
    HostSink b = { 2, 0, 0 }, c = { 3, 0, 0 };
    Handle hb = HANDLE_OF(b), hc = HANDLE_OF(c);
    api.keeper_keep(&k, &hb);
    api.keeper_keep(&k, &hc);
    api.keeper_forget(&k);
    for (int i = 0; i < 100; i++) api.pressure(20000);
    CHECK(releases == 1, 57);
    CHECK(api.pending() == 2, 58);
    api.drain();
    CHECK(releases == 1, 59);
    api.shutdown();
    CHECK(releases == 3 && order[1] == 3 && order[2] == 2, 60);
    CHECK(api.pending() == 0 && double_release == 0, 61);
    /* Switching back changes only objects created afterwards. */
    CHECK(api.set_policy(0) == 1, 62);
    CHECK(api.set_policy(7) == -1, 63);
    DROP(k);
    CHECK(UNLOAD(api.lib), 64);
    printf("policies deferred_rounds_ok owned_order=%d,%d\n", order[1], order[2]);
    return 0;
}

static Api* g_api;
static Handle g_keeper;
static HostSink g_extra[4];

/* Called while the shutdown loop runs a release: re-enters the library (a scoped sink
   released by the library's Drop) and registers one more object. */
static void reenter(HostSink* s) {
    if (s->id != 1) return;
    on_release = 0;
    Handle hx = HANDLE_OF(g_extra[0]);
    Handle hy = HANDLE_OF(g_extra[1]);
    g_api->sink_scope(&hx, 2);
    g_api->keeper_keep(&g_keeper, &hy);
}

static int scenario_reentrant(const char* path) {
    Api api;
    CHECK(bind_api(&api, path), 70);
    g_api = &api;
    CHECK(api.set_policy(1) == 0, 71);
    api.make_keeper(&g_keeper);
    g_extra[0].id = 100;
    g_extra[1].id = 101;
    HostSink a = { 1, 0, 0 }, b = { 2, 0, 0 };
    Handle ha = HANDLE_OF(a), hb = HANDLE_OF(b);
    api.keeper_keep(&g_keeper, &ha);
    api.keeper_keep(&g_keeper, &hb);
    /* Newest first: b (id 2), then a (id 1), whose release re-enters. */
    on_release = reenter;
    api.shutdown();
    /* b, a, then the scoped sink (released inline by the library), then the sink the
       release registered, released by the same shutdown loop. */
    CHECK(releases == 4, 72);
    CHECK(order[0] == 2 && order[1] == 1, 73);
    CHECK(g_extra[0].released == 1 && g_extra[1].released == 1, 74);
    CHECK(api.pending() == 0 && double_release == 0, 75);
    DROP(g_keeper);
    CHECK(UNLOAD(api.lib), 76);
    printf("reentrant releases=%d\n", releases);
    return 0;
}

#define THREADS 4
#define ITERS 200
static HostSink t_scoped[THREADS][ITERS];
static HostSink t_kept[THREADS][ITERS / 10];

typedef struct { Api* api; int t; } Job;

THREAD_FN(worker) {
    Job* j = (Job*)arg;
    Handle k;
    j->api->make_keeper(&k);
    for (int i = 0; i < ITERS; i++) {
        Handle hs = HANDLE_OF(t_scoped[j->t][i]);
        j->api->sink_scope(&hs, 1);
        if (i % 10 == 0) {
            Handle hk = HANDLE_OF(t_kept[j->t][i / 10]);
            j->api->keeper_keep(&k, &hk);
        }
        j->api->pressure(300);
    }
    DROP(k);
    THREAD_RET;
}

THREAD_FN(closer) {
    ((Api*)arg)->shutdown();
    THREAD_RET;
}

static int scenario_threads(const char* path) {
    Api api;
    CHECK(bind_api(&api, path), 80);
    CHECK(api.set_policy(1) == 0, 81);
    Job jobs[THREADS];
    host_thread th[THREADS];
    for (int t = 0; t < THREADS; t++) {
        jobs[t].api = &api;
        jobs[t].t = t;
        th[t] = thread_start(worker, &jobs[t]);
    }
    for (int t = 0; t < THREADS; t++) thread_join(th[t]);
    CHECK(releases == THREADS * ITERS, 82);
    CHECK(api.pending() == THREADS * (ITERS / 10), 83);
    /* The objects were handed over on worker threads; another thread closes them. */
    host_thread c = thread_start(closer, &api);
    thread_join(c);
    CHECK(releases == THREADS * ITERS + THREADS * (ITERS / 10), 84);
    CHECK(double_release == 0 && api.pending() == 0, 85);
    for (int t = 0; t < THREADS; t++) {
        for (int i = 0; i < ITERS; i++) CHECK(t_scoped[t][i].released == 1, 86);
        for (int i = 0; i < ITERS / 10; i++) CHECK(t_kept[t][i].released == 1, 87);
    }
    CHECK(UNLOAD(api.lib), 88);
    printf("threads releases=%d\n", releases);
    return 0;
}

int main(int argc, char** argv) {
    if (argc < 3) return 2;
    reset_counters();
    const char* s = argv[2];
    if (!strcmp(s, "shutdown_unload")) return scenario_shutdown_unload(argv[1]);
    if (!strcmp(s, "unload_without_shutdown")) return scenario_unload_without_shutdown(argv[1]);
    if (!strcmp(s, "exit_with_pending")) return scenario_exit_with_pending(argv[1]);
    if (!strcmp(s, "reload")) return scenario_reload(argv[1]);
    if (!strcmp(s, "policies")) return scenario_policies(argv[1]);
    if (!strcmp(s, "reentrant")) return scenario_reentrant(argv[1]);
    if (!strcmp(s, "threads")) return scenario_threads(argv[1]);
    return 3;
}
