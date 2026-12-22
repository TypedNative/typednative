#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <stddef.h>
#ifndef _WIN32
#include <poll.h>
#endif
static int destroyed;
typedef struct {
#ifdef _WIN32
    HANDLE event;
#else
    int pipe[2];
#endif
    int64_t forced_code;
} signal_state;
static signal_state* signal_new(void) {
    signal_state* s = calloc(1, sizeof *s); assert(s);
#ifdef _WIN32
    s->event = CreateEventW(0, TRUE, FALSE, 0); assert(s->event);
#else
    assert(pipe(s->pipe) == 0);
#endif
    return s;
}
static void signal_set(signal_state* s) {
#ifdef _WIN32
    assert(SetEvent(s->event));
#else
    char c = 1; assert(write(s->pipe[1], &c, 1) == 1);
#endif
}
static int64_t signal_probe(void* raw, tn_async_io_result* result, uintptr_t* waitable, int64_t* events) {
    signal_state* s = raw; int ready;
    if (s->forced_code) { result->value=-99; result->code=s->forced_code; return 1; }
#ifdef _WIN32
    *waitable = (uintptr_t)s->event; ready = WaitForSingleObject(s->event, 0) == WAIT_OBJECT_0;
#else
    struct pollfd p = {s->pipe[0], POLLIN, 0}; *waitable = (uintptr_t)s->pipe[0]; ready = poll(&p, 1, 0) > 0;
#endif
    *events = 1;
    if (!ready) return 0;
    result->value = 17; result->code = 0; return 1;
}
static void signal_destroy(void* raw, int64_t mode) {
    signal_state* s = raw; (void)mode;
#ifdef _WIN32
    assert(CloseHandle(s->event));
#else
    assert(close(s->pipe[0]) == 0); assert(close(s->pipe[1]) == 0);
#endif
    free(s); destroyed++;
}
static uintptr_t event_task(signal_state* s) {
    tn_async_io_spec spec = {-1, 0, signal_probe, signal_destroy};
    return tn_async_io_new(&spec, s);
}
typedef struct { uintptr_t child; int64_t* managed; } parent_state;
static int64_t parent_resume(void* raw, void* output) {
    parent_state* s = raw;
    if (!tn_async_step(s->child)) return 0;
    tn_async_io_result result = *(tn_async_io_result*)tn_async_take(s->child);
    tn_async_release(s->child); s->child = 0;
    if (s->managed) assert(*s->managed == 1234567);
    *(int64_t*)output = result.value + 1; return 1;
}
static void parent_destroy(void* raw, void* output, int64_t mode) {
    parent_state* s = raw; (void)output; (void)mode;
    if (s->child) tn_async_release(s->child);
    if (s->managed) {
#ifndef TN_NO_GC
        tn_gc_collect(); assert(*s->managed == 1234567);
#else
        assert(*s->managed == 1234567); tn_system_free(s->managed,0);
#endif
    }
}
typedef struct {
    uintptr_t dependency, scope;
    signal_state* signal;
} leaving_parent;

static int64_t leaving_parent_resume(void* raw, void* output) {
    leaving_parent* state = raw;
    (void)output;
    state->scope = tn_async_scope_enter();
    tn_async_spawn(tn_async_yield_task());
    return tn_async_step(state->dependency);
}

static void leaving_parent_destroy(void* raw, void* output, int64_t mode) {
    leaving_parent* state = raw;
    (void)output;
    assert(mode == 0);
    signal_set(state->signal);
    tn_async_scope_leave(state->scope);
    tn_async_release(state->dependency);
}

static void release_parent_during_scope_join(void) {
    tn_async_spec spec = {sizeof(leaving_parent), _Alignof(leaving_parent), 0, 1,
                         0, 0, leaving_parent_resume, leaving_parent_destroy};
    uintptr_t parent = tn_async_new(&spec);
    leaving_parent* state = tn_async_data(parent);
    state->signal = signal_new();
    state->dependency = event_task(state->signal);
    assert(tn_async_step(parent) == 0);
    tn_async_release(parent);
    assert(!tn_async_io_pending());
}

#ifdef _WIN32
static DWORD WINAPI delayed_signal(void* raw) { Sleep(12); signal_set(raw); return 0; }
#else
static void* delayed_signal(void* raw) { struct timespec t = {0,12000000}; nanosleep(&t, 0); signal_set(raw); return 0; }
#endif
#ifdef __linux__
static int64_t invalid_probe(void* raw, tn_async_io_result* result, uintptr_t* waitable, int64_t* events) {
    (void)result; *waitable=(uintptr_t)*(int*)raw; *events=1; return 0;
}
static void invalid_destroy(void* raw, int64_t mode) { (void)mode; free(raw); }
#endif
static int noise_done, noise_turns;
static int64_t noise_resume(void* data, void* output) {
    (void)output;
    if (noise_done) return 1;
    if (++noise_turns == 8) signal_set(*(signal_state**)data);
    assert(noise_turns < 1000); return 0;
}
static void noise_destroy(void* data, void* output, int64_t mode) { (void)data; (void)output; (void)mode; }
#ifdef _WIN32
static DWORD WINAPI delayed_cancel(void* raw) { Sleep(12); tn_cancel_signal((int64_t)(intptr_t)raw); return 0; }
#else
static void* delayed_cancel(void* raw) { struct timespec delay={0,12000000};nanosleep(&delay,0);tn_cancel_signal((int64_t)(intptr_t)raw);return 0; }
#endif
#ifdef _WIN32
static DWORD WINAPI delayed_pool_wake(void* raw) {
    Sleep(12);
    tn_pool_wait_notify((uintptr_t)raw);
    return 0;
}
#else
static void* delayed_pool_wake(void* raw) {
    struct timespec delay = {0, 12000000};
    nanosleep(&delay, NULL);
    tn_pool_wait_notify((uintptr_t)raw);
    return NULL;
}
#endif

// Wait for publication instead of guessing when the executor starts blocking.
// The Rust harness bounds the whole test and the caller joins before leaving.
#ifdef _WIN32
static DWORD WINAPI wake_observed_channel(void* raw) {
#else
static void* wake_observed_channel(void* raw) {
#endif
    tn_pool_wait_ticket* ticket = (tn_pool_wait_ticket*)raw;
    tn_cancel_token* latch = (tn_cancel_token*)(intptr_t)ticket->signal;
    while (!__atomic_load_n(&latch->observer, __ATOMIC_SEQ_CST)) {
#ifdef _WIN32
        Sleep(1);
#else
        struct timespec delay = {0, 1000000};
        nanosleep(&delay, NULL);
#endif
    }
    tn_pool_wait_notify((uintptr_t)ticket->queue);
    return 0;
}

static int channel_signaled(uintptr_t ticket) {
    return tn_cancel_is_set(((tn_pool_wait_ticket*)ticket)->signal) != 0;
}

static void check_channel_watches(void) {
    uintptr_t queue = tn_pool_wait_queue_new(4), a, b, c, d;
    assert(queue);
    assert(tn_channel_watch_join(queue, &a) == 1);
    assert(tn_channel_watch_join(queue, &b) == 1);
    assert(tn_channel_watch_join(queue, &c) == 1);
    assert(tn_channel_watch_join(queue, &d) == 1);
    int64_t token = tn_cancel_new(1);
    uintptr_t pending = tn_pool_wait_task(a, -1, token);
    assert(pending && !tn_async_step(pending));
    // An executor which has work never needs the backing event.
    tn_async_io_harvest(0);
    tn_cancel_token* latch = (tn_cancel_token*)(intptr_t)((tn_pool_wait_ticket*)a)->signal;
    assert(!tn_cancel_wait_handle((int64_t)(intptr_t)latch) && !latch->observer);
    tn_channel_wake_one(queue);
    assert(channel_signaled(a) && !channel_signaled(b));
    tn_channel_wake_one(queue);
    assert(channel_signaled(b) && !channel_signaled(c));
    tn_cancel_signal(token);
    tn_async_run(pending);
    assert(((tn_async_io_result*)tn_async_take(pending))->value == -10);
    tn_async_release(pending);
    tn_cancel_release(token);
    tn_channel_watch_leave(a, 0);
    assert(channel_signaled(c) && !channel_signaled(d));
    tn_channel_watch_leave(b, 1);
    assert(!channel_signaled(d));
    // Expiration after selection hands the notification on as well.
    pending = tn_pool_wait_task(c, 0, 0);
    tn_async_run(pending);
    assert(((tn_async_io_result*)tn_async_take(pending))->value == -9);
    tn_async_release(pending);
    tn_channel_watch_leave(c, 0);
    assert(channel_signaled(d));
    tn_channel_watch_leave(d, 1);

    // A pending pool wait and a channel can share the same executor.
    // Abandoning the selected channel task must still relay its wake.
    uintptr_t other = tn_pool_wait_queue_new(1), ordinary = 0;
    assert(other && tn_pool_wait_join(other, &ordinary) == 1);
    uintptr_t regular = tn_pool_wait_task(ordinary, -1, 0);
    assert(regular && !tn_async_step(regular));
    assert(tn_channel_watch_join(queue, &a) == 1);
    assert(tn_channel_watch_join(queue, &b) == 1);
    pending = tn_pool_wait_task(a, -1, 0);
    assert(pending && !tn_async_step(pending));
    tn_async_io_harvest(0);
    tn_channel_wake_one(queue);
    tn_async_release(pending);
    tn_channel_watch_leave(a, 0);
    assert(channel_signaled(b));
    pending = tn_pool_wait_task(b, -1, 0);
    tn_async_run(pending);
    assert(((tn_async_io_result*)tn_async_take(pending))->value == 1);
    tn_async_release(pending);
    tn_channel_watch_leave(b, 1);
    tn_pool_wait_notify(other);
    tn_async_run(regular);
    assert(((tn_async_io_result*)tn_async_take(regular))->value == 1);
    tn_async_release(regular);
    tn_pool_wait_leave(ordinary);
    tn_pool_wait_queue_free(other);

    // Race observer publication with a cross-thread wake repeatedly.
    for (int round = 0; round < 32; ++round) {
        // Exercise the transition to blocking with a cross-thread wake.
        assert(tn_channel_watch_join(queue, &a) == 1);
        pending = tn_pool_wait_task(a, -1, 0);
        assert(pending && !tn_async_step(pending));
#ifdef _WIN32
        HANDLE worker = CreateThread(NULL, 0, wake_observed_channel, (void*)a, 0, NULL);
        assert(worker);
#else
        pthread_t worker;
        assert(pthread_create(&worker, NULL, wake_observed_channel, (void*)a) == 0);
#endif
        tn_async_run(pending);
        assert(((tn_async_io_result*)tn_async_take(pending))->value == 1);
#ifdef _WIN32
        assert(WaitForSingleObject(worker, INFINITE) == WAIT_OBJECT_0);
        CloseHandle(worker);
#else
        assert(!pthread_join(worker, NULL));
#endif
        tn_async_release(pending);
        tn_channel_watch_leave(a, 1);
    }
    // A lone watch must wake on its deadline and on a separate cancel event.
    assert(tn_channel_watch_join(queue, &a) == 1);
    pending = tn_pool_wait_task(a, tn_clock_monotonic_ns()+10000000, 0);
    tn_async_run(pending);
    assert(((tn_async_io_result*)tn_async_take(pending))->value == -9);
    tn_async_release(pending);
    token = tn_cancel_new(1);
    assert(token);
    pending = tn_pool_wait_task(a, -1, token);
    assert(pending && !tn_async_step(pending));
#ifdef _WIN32
    HANDLE canceller = CreateThread(NULL, 0, delayed_cancel, (void*)(intptr_t)token, 0, NULL);
    assert(canceller);
#else
    pthread_t canceller;
    assert(!pthread_create(&canceller, NULL, delayed_cancel, (void*)(intptr_t)token));
#endif
    tn_async_run(pending);
    assert(((tn_async_io_result*)tn_async_take(pending))->value == -10);
#ifdef _WIN32
    assert(WaitForSingleObject(canceller, INFINITE) == WAIT_OBJECT_0);
    CloseHandle(canceller);
#else
    assert(!pthread_join(canceller, NULL));
#endif
    tn_async_release(pending);
    tn_cancel_release(token);
    tn_channel_watch_leave(a, 0);
    tn_pool_wait_queue_free(queue);
}

static void check_pool_wait_queue(void) {
    assert(!tn_pool_wait_queue_new(0));
    uintptr_t queue = tn_pool_wait_queue_new(2), a = 0, b = 0, extra = 0;
    assert(queue && tn_pool_wait_join(queue, &a) == 1 && tn_pool_wait_join(queue, &b) == 1);
    assert(tn_pool_wait_join(queue, &extra) == 0 && !extra);
    uintptr_t parked = tn_pool_wait_task(a, -1, 0);
    assert(parked && !tn_async_step(parked));
    tn_pool_wait_notify(queue);
    /* A wake published before the other task starts is still visible. */
    uintptr_t ready = tn_pool_wait_task(b, -1, 0);
    assert(ready);
    tn_async_run(parked); tn_async_run(ready);
    assert(((tn_async_io_result*)tn_async_take(parked))->value == 1);
    assert(((tn_async_io_result*)tn_async_take(ready))->value == 1);
    tn_async_release(parked); tn_async_release(ready);
    assert(tn_pool_wait_join(queue, &extra) == 0 && !extra);
    tn_pool_wait_leave(a); tn_pool_wait_leave(b);

    assert(tn_pool_wait_join(queue, &extra) == 1);
    uintptr_t timed = tn_pool_wait_task(extra, tn_clock_monotonic_ns()+10000000, 0);
    assert(timed);
    tn_async_run(timed);
    assert(((tn_async_io_result*)tn_async_take(timed))->value == -9);
    tn_async_release(timed); tn_pool_wait_leave(extra);

    int64_t token = tn_cancel_new(1);
    assert(token && tn_pool_wait_join(queue, &extra) == 1);
    assert(tn_pool_wait_sync(extra, tn_clock_monotonic_ns()+1000000, token) == -9);
    uintptr_t cancelled = tn_pool_wait_task(extra, -1, token);
    assert(cancelled && !tn_async_step(cancelled));
    tn_cancel_signal(token);
    assert(tn_pool_wait_sync(extra, -1, token) == -10);
    tn_cancel_release(token);
    tn_pool_wait_queue_free(queue);
    tn_pool_wait_leave(extra);
    tn_async_run(cancelled);
    assert(((tn_async_io_result*)tn_async_take(cancelled))->value == -10);
    tn_async_release(cancelled);

    queue = tn_pool_wait_queue_new(1);
    assert(queue && tn_pool_wait_join(queue, &extra) == 1);
    uintptr_t abandoned = tn_pool_wait_task(extra, -1, 0);
    assert(abandoned && !tn_async_step(abandoned));
    tn_async_release(abandoned); tn_pool_wait_leave(extra);
    assert(tn_pool_wait_join(queue, &extra) == 1);
#ifdef _WIN32
    HANDLE thread = CreateThread(NULL, 0, delayed_pool_wake, (void*)queue, 0, NULL);
    assert(thread);
#else
    pthread_t thread;
    assert(pthread_create(&thread, NULL, delayed_pool_wake, (void*)queue) == 0);
#endif
    assert(tn_pool_wait_sync(extra, tn_clock_monotonic_ns()+1000000000, 0) == 1);
#ifdef _WIN32
    assert(WaitForSingleObject(thread, INFINITE) == WAIT_OBJECT_0);
    CloseHandle(thread);
#else
    assert(pthread_join(thread, NULL) == 0);
#endif
    tn_pool_wait_leave(extra);
    assert(tn_pool_wait_join(queue, &extra) == 1);
    uintptr_t global = tn_pool_wait_queue_new(1), other = 0;
    assert(global && tn_pool_wait_join_other(global, extra, &other) == 1);
    uintptr_t shared = tn_pool_wait_task(extra, -1, 0);
    assert(shared && !tn_async_step(shared));
    tn_pool_wait_notify(global);
    assert(tn_pool_wait_sync(extra, -1, 0) == 1);
    tn_async_run(shared);
    assert(((tn_async_io_result*)tn_async_take(shared))->value == 1);
    tn_async_release(shared);
    tn_pool_wait_leave(other); tn_pool_wait_queue_free(global);
    tn_pool_wait_leave(extra); tn_pool_wait_queue_free(queue);
}

int main(void) {
    check_pool_wait_queue();
    check_channel_watches();
    _Static_assert(sizeof(tn_async_io_result) == 16, "event output size");
    _Static_assert(_Alignof(tn_async_io_result) == 8, "event output alignment");
    _Static_assert(offsetof(tn_async_io_result, code) == 8, "event output native error offset");
    /* Deliberately register no stack: the parked frame must own its GC roots. */
    uintptr_t unstarted = event_task(signal_new()); tn_async_release(unstarted); assert(destroyed == 1);
    signal_state* s = signal_new(); uintptr_t child = event_task(s);
    tn_async_spec ps = {sizeof(parent_state), _Alignof(parent_state), 8, 8, 0, 0, parent_resume, parent_destroy};
    uintptr_t parent = tn_async_new(&ps); ((parent_state*)tn_async_data(parent))->child = child;
#ifndef TN_NO_GC
    ((parent_state*)tn_async_data(parent))->managed=tn_gc_alloc_desc(8,8,0);
#else
    ((parent_state*)tn_async_data(parent))->managed=tn_system_alloc(8,8);
#endif
    *(((parent_state*)tn_async_data(parent))->managed)=1234567;
    assert(tn_async_step(parent) == 0);
#ifndef TN_NO_GC
    tn_gc_collect(); assert(tn_gc_object_count()==1);
#endif
#ifdef _WIN32
    HANDLE thread = CreateThread(0,0,delayed_signal,s,0,0); assert(thread);
#else
    pthread_t thread; assert(pthread_create(&thread,0,delayed_signal,s) == 0);
#endif
    tn_async_run(parent); assert(*(int64_t*)tn_async_take(parent) == 18); tn_async_release(parent);
#ifdef _WIN32
    assert(WaitForSingleObject(thread,INFINITE) == WAIT_OBJECT_0); CloseHandle(thread);
#else
    assert(pthread_join(thread,0) == 0);
#endif
    assert(destroyed == 2);
#ifndef TN_NO_GC
    tn_gc_collect(); assert(tn_gc_object_count()==0);
#endif
    uintptr_t tasks[96]; signal_state* states[96];
    for (int i=0;i<96;i++) { states[i]=signal_new();tasks[i]=event_task(states[i]);assert(tn_async_step(tasks[i])==0); }
    for (int i=0;i<96;i++) signal_set(states[i]);
    for (int i=0;i<96;i++) { tn_async_run(tasks[i]); assert(((tn_async_io_result*)tn_async_take(tasks[i]))->value==17);tn_async_release(tasks[i]); }
    for (int i=0;i<96;i++) { signal_state* pending=signal_new();uintptr_t t=event_task(pending);assert(tn_async_step(t)==0);signal_set(pending);tn_async_release(t); }
    assert(destroyed == 194);
    signal_state* ready=signal_new();signal_set(ready);uintptr_t untaken=event_task(ready);tn_async_run(untaken);tn_async_release(untaken);
    tn_async_io_spec deadline_spec={tn_clock_monotonic_ns()+10000000,0,signal_probe,signal_destroy};
    uintptr_t timed=tn_async_io_new(&deadline_spec,signal_new());tn_async_run(timed);assert(((tn_async_io_result*)tn_async_take(timed))->value==-9);tn_async_release(timed);
    for (int wake=0;wake<2;wake++) {
        int64_t token=tn_cancel_new(wake); assert(token);
        tn_async_io_spec cancel_spec={-1,token,signal_probe,signal_destroy};
        uintptr_t cancelled=tn_async_io_new(&cancel_spec,signal_new());assert(!tn_async_step(cancelled));
#ifdef _WIN32
        HANDLE thread=CreateThread(0,0,delayed_cancel,(void*)(intptr_t)token,0,0);assert(thread);
#else
        pthread_t thread;assert(pthread_create(&thread,0,delayed_cancel,(void*)(intptr_t)token)==0);
#endif
        tn_async_run(cancelled);assert(((tn_async_io_result*)tn_async_take(cancelled))->value==-10);tn_async_release(cancelled);
#ifdef _WIN32
        assert(WaitForSingleObject(thread,INFINITE)==WAIT_OBJECT_0);CloseHandle(thread);
#else
        assert(pthread_join(thread,0)==0);
#endif
        tn_cancel_release(token);
    }
    int64_t token=tn_cancel_new(1);tn_cancel_signal(token);
    tn_async_io_spec stopped_spec={0,token,signal_probe,signal_destroy};
    uintptr_t stopped=tn_async_io_new(&stopped_spec,signal_new());tn_async_run(stopped);assert(((tn_async_io_result*)tn_async_take(stopped))->value==-10);tn_async_release(stopped);tn_cancel_release(token);
    signal_state* fairness=signal_new();uintptr_t parked=event_task(fairness);assert(!tn_async_step(parked));
    uintptr_t scope=tn_async_scope_enter();tn_async_spec ns={sizeof(void*),_Alignof(void*),0,1,0,0,noise_resume,noise_destroy};
    uintptr_t noise=tn_async_new(&ns);*(signal_state**)tn_async_data(noise)=fairness;tn_async_spawn(noise);
    tn_async_run(parked);assert(((tn_async_io_result*)tn_async_take(parked))->value==17);noise_done=1;tn_async_release(parked);tn_async_scope_leave(scope);assert(noise_turns>=8 && noise_turns<1000);
    signal_state* first=signal_new();first->forced_code=111;uintptr_t a=event_task(first);
    signal_state* second=signal_new();second->forced_code=222;uintptr_t b=event_task(second);
    tn_async_run(a);tn_async_run(b);assert(((tn_async_io_result*)tn_async_take(a))->code==111);assert(((tn_async_io_result*)tn_async_take(b))->code==222);tn_async_release(a);tn_async_release(b);
#ifdef __linux__
    /* A broken native descriptor must not fail an unrelated parked task. */
    signal_state* healthy=signal_new(); uintptr_t healthy_task=event_task(healthy); assert(!tn_async_step(healthy_task));
    int broken_pipe[2]; assert(pipe(broken_pipe)==0); int* broken=malloc(sizeof(int)); assert(broken); *broken=broken_pipe[0];
    tn_async_io_spec broken_spec={-1,0,invalid_probe,invalid_destroy}; uintptr_t broken_task=tn_async_io_new(&broken_spec,broken);assert(!tn_async_step(broken_task));
    assert(close(broken_pipe[0])==0);assert(close(broken_pipe[1])==0);tn_async_io_harvest(0);
    assert(tn_async_step(broken_task));assert(((tn_async_io_result*)tn_async_take(broken_task))->code==EBADF);tn_async_release(broken_task);
    signal_set(healthy);tn_async_run(healthy_task);assert(((tn_async_io_result*)tn_async_take(healthy_task))->value==17);tn_async_release(healthy_task);
#endif
    uintptr_t unsupported=tn_net_async_ready_task(0,1,-1,0);
    tn_async_run(unsupported);assert(((tn_async_io_result*)tn_async_take(unsupported))->value==-15);tn_async_release(unsupported);
    release_parent_during_scope_join();
    assert(!tn_async_io_pending());
#ifdef TN_NO_GC
    assert(tn_alloc_count()==tn_free_count());
#endif
    puts("event lifecycle and wake propagation passed"); return 0;
}
