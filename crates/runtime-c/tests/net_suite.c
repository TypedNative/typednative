/* Phase 51 section 2.25: the conformance suite of the std.net bridge (the net fragment, crates/runtime-c/src/net.c),
   run on loopback against the compiled runtime. It prints one `key=value` line per observation and `done`. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <windows.h>
typedef HANDLE thr_t;
typedef struct { void* (*f)(void*); void* a; } tramp_t;
static DWORD WINAPI tramp(LPVOID p) { tramp_t t = *(tramp_t*)p; free(p); t.f(t.a); return 0; }
static thr_t spawn(void* (*f)(void*), void* a) { tramp_t* t = (tramp_t*)malloc(sizeof *t); t->f = f; t->a = a; return CreateThread(0, 0, tramp, t, 0, 0); }
static void join(thr_t t) { WaitForSingleObject(t, INFINITE); CloseHandle(t); }
static void sleep_ms(int ms) { Sleep(ms); }
#else
#include <pthread.h>
#include <signal.h>
#include <time.h>
typedef pthread_t thr_t;
static thr_t spawn(void* (*f)(void*), void* a) { pthread_t t; pthread_create(&t, 0, f, a); return t; }
static void join(thr_t t) { pthread_join(t, 0); }
static void sleep_ms(int ms) { struct timespec t; t.tv_sec = ms / 1000; t.tv_nsec = (ms % 1000) * 1000000L; nanosleep(&t, 0); }
#endif

int64_t tn_net_listen(const uint8_t* addr, int64_t family, int64_t port, int64_t scope, int64_t backlog);
int64_t tn_net_connect(const uint8_t* addr, int64_t family, int64_t port, int64_t scope, int64_t timeout_ms, int64_t token);
int64_t tn_net_accept(int64_t listener, int64_t timeout_ms, int64_t token);
int64_t tn_net_read(int64_t h, uint8_t* buf, int64_t cap, int64_t timeout_ms, int64_t token);
int64_t tn_net_write(int64_t h, const uint8_t* buf, int64_t len, int64_t timeout_ms, int64_t token);
int64_t tn_net_shutdown_write(int64_t h);
int64_t tn_net_addr(int64_t h, int64_t which, uint8_t* out);
int64_t tn_net_close(int64_t h);

enum { REFUSED = 5, INUSE = 3, TIMEDOUT = 9, CANCELLED = 10 };
static int failures;
#define CHECK(c, ...) do { if (!(c)) { printf("FAIL line %d: ", __LINE__); printf(__VA_ARGS__); printf("\n"); failures++; } } while (0)
static uint8_t LO4[16] = { 127, 0, 0, 1 };
static uint8_t LO6[16] = { 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1 };
static double ms_since(int64_t t0) { return (double)(tn_clock_monotonic_ns() - t0) / 1e6; }
static int cmpd(const void* a, const void* b) { double x = *(const double*)a, y = *(const double*)b; return x < y ? -1 : x > y; }
static int port_of(int64_t h) { uint8_t o[24]; tn_net_addr(h, 0, o); return o[16] | (o[17] << 8); }

typedef struct { int64_t listener; } srv_t;
static void* echo_main(void* p) {
    srv_t* s = (srv_t*)p; uint8_t buf[8192];
    int64_t c = tn_net_accept(s->listener, 5000, 0);
    if (c < 0) return 0;
    for (;;) {
        int64_t n = tn_net_read(c, buf, sizeof buf, 5000, 0);
        if (n <= 0) break;
        if (tn_net_write(c, buf, n, 5000, 0) != n) break;
    }
    tn_net_shutdown_write(c);
    tn_net_close(c);
    return 0;
}
static void t_echo(const uint8_t* lo, int family, const char* tag) {
    int64_t l = tn_net_listen(lo, family, 0, 0, 8), c; srv_t s; thr_t th;
    enum { N = 300000 }; uint8_t* out = (uint8_t*)malloc(N); uint8_t* in = (uint8_t*)malloc(N); int64_t got = 0, sent = 0; int i;
    if (l < 0) { printf("%s=unavailable\n", tag); free(out); free(in); return; }
    s.listener = l; th = spawn(echo_main, &s);
    c = tn_net_connect(lo, family, port_of(l), 0, 3000, 0); CHECK(c >= 0, "connect %lld", (long long)c);
    for (i = 0; i < N; i++) out[i] = (uint8_t)(i * 31);
    while (c >= 0 && (sent < N || got < N)) {
        if (sent < N) { int64_t chunk = N - sent < 16384 ? N - sent : 16384, w = tn_net_write(c, out + sent, chunk, 3000, 0); CHECK(w > 0, "write %lld", (long long)w); if (w <= 0) break; sent += w; }
        { int64_t r = tn_net_read(c, in + got, N - got, 3000, 0); CHECK(r > 0, "read %lld", (long long)r); if (r <= 0) break; got += r; }
    }
    CHECK(got == N && memcmp(in, out, N) == 0, "echo mismatch %lld", (long long)got);
    if (c >= 0) {
        uint8_t b, pa[24], la[24];
        CHECK(tn_net_addr(c, 1, pa) == family && (pa[16] | (pa[17] << 8)) == port_of(l), "peer address");
        CHECK(tn_net_addr(c, 0, la) == family, "local address family");
        tn_net_shutdown_write(c);
        CHECK(tn_net_read(c, &b, 1, 3000, 0) == 0, "no end of stream after half close");
        tn_net_close(c);
    }
    join(th); tn_net_close(l); free(out); free(in);
    printf("%s=ok\n", tag);
}
static void t_refused(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 1), c; int port = port_of(l); int64_t t0;
    tn_net_close(l);
    t0 = tn_clock_monotonic_ns(); c = tn_net_connect(LO4, 4, port, 0, 3000, 0);
    CHECK(c == -REFUSED, "refused: %lld", (long long)c);
    CHECK(ms_since(t0) < 2500, "refused took %.1f ms", ms_since(t0));
    printf("refused=%lld\n", (long long)c);
}
static void t_inuse(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 1), l2 = tn_net_listen(LO4, 4, port_of(l), 0, 1);
    CHECK(l2 == -INUSE, "second listener: %lld", (long long)l2);
    printf("inuse=%lld\n", (long long)l2);
    if (l2 >= 0) tn_net_close(l2);
    tn_net_close(l);
}
static void t_timeouts(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8), c, r, t0; srv_t s; thr_t th; uint8_t b[16]; double d;
    s.listener = l; th = spawn(echo_main, &s);
    c = tn_net_connect(LO4, 4, port_of(l), 0, 3000, 0); CHECK(c >= 0, "connect");
    t0 = tn_clock_monotonic_ns(); r = tn_net_read(c, b, sizeof b, 200, 0); d = ms_since(t0);
    CHECK(r == -TIMEDOUT, "read timeout: %lld", (long long)r);
    CHECK(d >= 180 && d < 600, "read timeout took %.1f ms", d);
    CHECK(tn_net_write(c, (const uint8_t*)"hello", 5, 1000, 0) == 5, "write after timeout");
    r = tn_net_read(c, b, sizeof b, 2000, 0); CHECK(r == 5 && memcmp(b, "hello", 5) == 0, "echo after timeout: %lld", (long long)r);
    printf("read_timeout=%lld\n", (long long)-TIMEDOUT);
    tn_net_close(c); join(th); tn_net_close(l);
}
typedef struct { int64_t token; int delay; int64_t fired; } fire_t;
static void* fire_main(void* p) { fire_t* f = (fire_t*)p; sleep_ms(f->delay); f->fired = tn_clock_monotonic_ns(); tn_cancel_signal(f->token); return 0; }
static void t_cancel(const char* what, int kind, int wake) {
    enum { N = 150 }; static double lat[N]; int i, bad = 0;
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8), c = 0, peer = 0; uint8_t b[8];
    if (kind) { c = tn_net_connect(LO4, 4, port_of(l), 0, 3000, 0); peer = tn_net_accept(l, 3000, 0); }
    for (i = 0; i < N; i++) {
        fire_t f; thr_t th; int64_t r, back, tok = tn_cancel_new(wake);
        f.token = tok; f.delay = 20; f.fired = 0;
        th = spawn(fire_main, &f);
        if (kind == 0) { int64_t a = tn_net_accept(l, 5000, tok); r = a < 0 ? a : 0; if (a >= 0) tn_net_close(a); }
        else r = tn_net_read(c, b, sizeof b, 5000, tok);
        back = tn_clock_monotonic_ns(); join(th);
        if (r != -CANCELLED) bad++;
        lat[i] = (double)(back - f.fired) / 1e6;
        tn_cancel_release(tok);
    }
    qsort(lat, N, sizeof lat[0], cmpd);
    CHECK(bad == 0, "%s: %d of %d not cancelled", what, bad, N);
    printf("%s_p50=%.3f\n%s_p90=%.3f\n%s_p99=%.3f\n", what, lat[N / 2], what, lat[N * 9 / 10], what, lat[N * 99 / 100]);
    if (peer > 0) tn_net_close(peer);
    if (c > 0) tn_net_close(c);
    tn_net_close(l);
}
static void t_preset(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8), tok = tn_cancel_new(1), t0, r;
    tn_cancel_signal(tok);
    t0 = tn_clock_monotonic_ns(); r = tn_net_accept(l, 5000, tok);
    CHECK(r == -CANCELLED && ms_since(t0) < 100, "a set token cancels at once: %lld in %.1f ms", (long long)r, ms_since(t0));
    printf("preset=%lld\n", (long long)r);
    tn_cancel_release(tok); tn_net_close(l);
}
static void t_ready_cancel(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8), tok = tn_cancel_new(1);
    int64_t c = tn_net_connect(LO4, 4, port_of(l), 0, 1000, 0), p, r;
    uint8_t b = 0;
    CHECK(c >= 0, "connect for ready cancellation");
    if (c < 0) { tn_net_close(l); tn_cancel_release(tok); return; }
    sleep_ms(10);
    tn_cancel_signal(tok);
    r = tn_net_accept(l, 1000, tok);
    CHECK(r == -CANCELLED, "ready accept must not consume a connection: %lld", (long long)r);
    if (r >= 0) tn_net_close(r);
    p = tn_net_accept(l, 100, 0);
    CHECK(p >= 0, "connection is still queued: %lld", (long long)p);
    if (p < 0) { tn_net_close(c); tn_net_close(l); tn_cancel_release(tok); return; }
    CHECK(tn_net_write(c, (const uint8_t*)"r", 1, 1000, 0) == 1, "queue one byte");
    sleep_ms(10);
    r = tn_net_read(p, &b, 1, 1000, tok);
    CHECK(r == -CANCELLED, "ready read must not consume bytes: %lld", (long long)r);
    CHECK(tn_net_read(p, &b, 1, 100, 0) == 1 && b == 'r', "cancelled read keeps the byte");
    r = tn_net_write(p, (const uint8_t*)"w", 1, 1000, tok);
    CHECK(r == -CANCELLED, "ready write must not send bytes: %lld", (long long)r);
    CHECK(tn_net_read(c, &b, 1, 30, 0) == -TIMEDOUT, "cancelled write sends no byte");
    CHECK(tn_net_write(c, (const uint8_t*)"d", 1, 1000, 0) == 1, "queue a byte for expired read");
    sleep_ms(10);
    CHECK(tn_net_read(p, &b, 1, 0, 0) == -TIMEDOUT, "expired read must not consume bytes");
    CHECK(tn_net_read(p, &b, 1, 100, 0) == 1 && b == 'd', "expired read keeps the byte");
    CHECK(tn_net_write(p, (const uint8_t*)"d", 1, 0, 0) == -TIMEDOUT, "expired write sends no byte");
    CHECK(tn_net_connect(LO4, 4, port_of(l), 0, 0, 0) == -TIMEDOUT, "expired connect starts no attempt");
    CHECK(tn_net_accept(l, 30, 0) == -TIMEDOUT, "expired connect queues no connection");
    tn_cancel_release(tok); tn_net_close(p); tn_net_close(c); tn_net_close(l);
    printf("ready_cancel=ok\n");
}
static void* delayed_byte(void* p) {
    sleep_ms(20);
    tn_net_write(*(int64_t*)p, (const uint8_t*)"x", 1, 1000, 0);
    return 0;
}
static void t_read_after_wake(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8);
    int64_t c = tn_net_connect(LO4, 4, port_of(l), 0, 1000, 0), p = tn_net_accept(l, 1000, 0);
    int64_t tok = tn_cancel_new(1), start, r; uint8_t b;
    thr_t sender, watchdog; fire_t f;
    CHECK(c >= 0 && p >= 0, "connected pair for repeated read");
    if (c < 0 || p < 0) { if (c >= 0) tn_net_close(c); if (p >= 0) tn_net_close(p); tn_net_close(l); tn_cancel_release(tok); return; }
    sender = spawn(delayed_byte, &p);
    CHECK(tn_net_read(c, &b, 1, 1000, 0) == 1 && b == 'x', "first read wakes on one byte");
    join(sender);
    // A stale socket event must not turn the next wait into an endless ready/would-block loop.
    // The token bounds the broken implementation so this regression fails instead of hanging CI.
    f.token = tok; f.delay = 250; f.fired = 0; watchdog = spawn(fire_main, &f);
    start = tn_clock_monotonic_ns(); r = tn_net_read(c, &b, 1, 30, tok);
    CHECK(r == -TIMEDOUT && ms_since(start) < 200, "second read respects deadline after a wake: %lld in %.1f ms", (long long)r, ms_since(start));
    join(watchdog);
    CHECK(tn_net_write(p, (const uint8_t*)"y", 1, 1000, 0) == 1, "write after repeated read timeout");
    CHECK(tn_net_read(c, &b, 1, 100, 0) == 1 && b == 'y', "read after repeated read timeout");
    tn_cancel_release(tok); tn_net_close(p); tn_net_close(c); tn_net_close(l);
    printf("read_after_wake=ok\n");
}
#ifndef _WIN32
static void ignore_signal(int sig) { (void)sig; }
static void* interrupt_wait(void* p) {
    pthread_t target = *(pthread_t*)p;
    int i;
    for (i = 0; i < 50; i++) { sleep_ms(5); pthread_kill(target, SIGUSR1); }
    return 0;
}
static void t_interrupted_deadline(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8);
    int64_t c = tn_net_connect(LO4, 4, port_of(l), 0, 1000, 0), p = tn_net_accept(l, 1000, 0), start, r;
    struct sigaction action, previous; pthread_t target = pthread_self(); thr_t interrupter; uint8_t b;
    CHECK(c >= 0 && p >= 0, "connected pair for interrupted wait");
    if (c < 0 || p < 0) { if (c >= 0) tn_net_close(c); if (p >= 0) tn_net_close(p); tn_net_close(l); return; }
    memset(&action, 0, sizeof action); action.sa_handler = ignore_signal; sigemptyset(&action.sa_mask);
    CHECK(sigaction(SIGUSR1, &action, &previous) == 0, "install interrupt handler");
    interrupter = spawn(interrupt_wait, &target);
    start = tn_clock_monotonic_ns(); r = tn_net_read(c, &b, 1, 30, 0);
    CHECK(r == -TIMEDOUT && ms_since(start) < 150, "EINTR must not restart the budget: %lld in %.1f ms", (long long)r, ms_since(start));
    join(interrupter); sigaction(SIGUSR1, &previous, 0);
    tn_net_close(p); tn_net_close(c); tn_net_close(l);
    printf("interrupted_deadline=ok\n");
}
#endif
static void t_write_timeout(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8), c = tn_net_connect(LO4, 4, port_of(l), 0, 3000, 0), p = tn_net_accept(l, 3000, 0);
    int64_t len = 256LL << 20; uint8_t* buf = (uint8_t*)calloc(1, (size_t)len), *sink = (uint8_t*)malloc(1 << 20); int64_t t0 = tn_clock_monotonic_ns(), w, drained = 0; double d;
    w = tn_net_write(c, buf, len, 300, 0); d = ms_since(t0);
    CHECK(w > 0 && w < len, "a timed-out write returns a partial count, got %lld", (long long)w);
    CHECK(d >= 250 && d < 1000, "write timeout took %.1f ms", d);
    while (drained < w) { int64_t r = tn_net_read(p, sink, 1 << 20, 2000, 0); if (r <= 0) break; drained += r; }
    CHECK(drained == w, "drained %lld of %lld", (long long)drained, (long long)w);
    CHECK(tn_net_write(c, (const uint8_t*)"x", 1, 1000, 0) == 1, "write after a timed-out write");
    printf("write_partial=%d\n", w > 0 && w < len);
    free(sink); free(buf); tn_net_close(c); tn_net_close(p); tn_net_close(l);
}
static void t_half_close(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8), c = tn_net_connect(LO4, 4, port_of(l), 0, 3000, 0), p = tn_net_accept(l, 3000, 0); uint8_t b[8]; int64_t r;
    tn_net_shutdown_write(p);
    CHECK(tn_net_read(c, b, sizeof b, 2000, 0) == 0, "client sees the server's end of stream");
    CHECK(tn_net_write(c, (const uint8_t*)"late", 4, 1000, 0) == 4, "client writes after the peer's FIN");
    r = tn_net_read(p, b, sizeof b, 2000, 0); CHECK(r == 4, "server reads after its own half close: %lld", (long long)r);
    CHECK(tn_net_shutdown_write(p) == 0, "shutdown_write is idempotent");
    printf("half_close=ok\n");
    tn_net_close(c); tn_net_close(p); tn_net_close(l);
}
static void t_peer_close(void) {
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8), c = tn_net_connect(LO4, 4, port_of(l), 0, 1000, 0);
    int64_t p = tn_net_accept(l, 1000, 0); uint8_t b;
    CHECK(c >= 0 && p >= 0, "connected pair for peer close");
    if (c >= 0 && p >= 0) {
        CHECK(tn_net_write(p, (const uint8_t*)"f", 1, 1000, 0) == 1, "peer sends final byte");
        CHECK(tn_net_close(p) == 0, "peer closes"); p = -1;
        CHECK(tn_net_read(c, &b, 1, 1000, 0) == 1 && b == 'f', "final byte precedes EOF");
        CHECK(tn_net_read(c, &b, 1, 1000, 0) == 0, "peer close is EOF");
        CHECK(tn_net_read(c, &b, 1, 1000, 0) == 0, "EOF persists");
    }
    if (p >= 0) tn_net_close(p);
    if (c >= 0) tn_net_close(c);
    tn_net_close(l); printf("peer_close=ok\n");
}

typedef struct { int64_t socket, result; tn_gc_thread* registered; atomic_int ready; int intact; } gc_read_t;
static void gc_read_body(gc_read_t* c) {
    uint8_t* volatile buffer = (uint8_t*)tn_gc_alloc(32, 8);
    buffer[31] = 0x5a;
    c->registered = tn_gc_self;
    atomic_store_explicit(&c->ready, 1, memory_order_release);
    c->result = tn_net_read(c->socket, buffer, 1, 3000, 0);
    c->intact = buffer[0] == 'g' && buffer[31] == 0x5a;
}
static void* gc_read_main(void* p) {
    char bottom; tn_gc_thread_enter(&bottom);
    gc_read_body((gc_read_t*)p);
    tn_gc_thread_exit(); return 0;
}
static void* gc_garbage_main(void* unused) {
    char bottom; int i; (void)unused; tn_gc_thread_enter(&bottom);
    for (i = 0; i < 24; i++) { uint8_t* p = (uint8_t*)tn_gc_alloc(32, 8); p[0] = (uint8_t)i; }
    tn_gc_thread_exit(); return 0;
}
static void t_gc_during_read(void) {
    char bottom; gc_read_t c; thr_t reader, garbage; int blocked = 0; size_t before, after;
    int64_t l = tn_net_listen(LO4, 4, 0, 0, 8), client = tn_net_connect(LO4, 4, port_of(l), 0, 1000, 0);
    int64_t peer = tn_net_accept(l, 1000, 0), start;
    CHECK(client >= 0 && peer >= 0, "connected pair for GC wait");
    if (client < 0 || peer < 0) { if (client >= 0) tn_net_close(client); if (peer >= 0) tn_net_close(peer); tn_net_close(l); return; }
    tn_gc_init(&bottom);
    memset(&c, 0, sizeof c); atomic_init(&c.ready, 0); c.socket = client;
    garbage = spawn(gc_garbage_main, 0); join(garbage);
    reader = spawn(gc_read_main, &c); start = tn_clock_monotonic_ns();
    while (ms_since(start) < 500) {
        if (atomic_load_explicit(&c.ready, memory_order_acquire)) {
            tn_gc_lock(&tn_gc_reg_lock); blocked = c.registered->blocked; tn_gc_unlock(&tn_gc_reg_lock);
            if (blocked) break;
        }
        sleep_ms(1);
    }
    CHECK(blocked, "registered reader enters collector blocking region before data arrives");
    if (blocked) {
        before = tn_gc_object_count(); tn_gc_collect(); after = tn_gc_object_count();
        CHECK(before >= 25 && after >= 1 && after <= before - 24, "actual collection reclaims garbage during read: %zu -> %zu", before, after);
        tn_gc_lock(&tn_gc_reg_lock); blocked = c.registered->blocked; tn_gc_unlock(&tn_gc_reg_lock);
        CHECK(blocked, "reader is still blocked when collection finishes");
        printf("gc_during_read_objects=%zu,%zu\n", before, after);
    }
    CHECK(tn_net_write(peer, (const uint8_t*)"g", 1, 1000, 0) == 1, "wake reader after collection");
    TN_GC_BLOCKING(join(reader));
    CHECK(c.result == 1 && c.intact, "reader's managed buffer survives collection and receives data");
    tn_gc_thread_exit(); tn_net_close(peer); tn_net_close(client); tn_net_close(l);
    printf("gc_during_read=ok\n");
}
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0);
    t_read_after_wake(); t_ready_cancel();
#ifndef _WIN32
    t_interrupted_deadline();
#endif
    t_echo(LO4, 4, "echo4"); t_echo(LO6, 6, "echo6");
    t_refused(); t_inuse(); t_timeouts(); t_preset(); t_write_timeout(); t_half_close();
    t_cancel("accept_signaled", 0, 1); t_cancel("accept_polled", 0, 0);
    t_cancel("read_signaled", 1, 1); t_cancel("read_polled", 1, 0);
    t_peer_close(); t_gc_during_read();
    printf("failures=%d\ndone\n", failures);
    return failures != 0;
}
