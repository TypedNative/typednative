/* Test-only syscall interposition. The collector/token runtime is a separate TU. */
#define _GNU_SOURCE 1
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#include <mswsock.h>
#include <mstcpip.h>
typedef SOCKET native_sock;
#define BAD_SOCKET INVALID_SOCKET
static void pause_ms(int ms) { Sleep((DWORD)ms); }
#else
#include <unistd.h>
#include <pthread.h>
#include <time.h>
#include <sys/socket.h>
#include <netinet/in.h>
#include <netdb.h>
typedef int native_sock;
#define BAD_SOCKET (-1)
static void pause_ms(int ms) { struct timespec t = {ms / 1000, (ms % 1000) * 1000000L}; nanosleep(&t, 0); }
#endif
static int failures;
#define CHECK(c, text) do { if (!(c)) { printf("FAIL %d: %s\n", __LINE__, text); __atomic_add_fetch(&failures, 1, __ATOMIC_RELAXED); } } while (0)
static int load(int* p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static void store(int* p, int v) { __atomic_store_n(p, v, __ATOMIC_RELEASE); }
static int await(int* p, int value, int ms) {
    int i; for (i = 0; i < ms; i++) { if (load(p) == value) return 1; pause_ms(1); }
    return load(p) == value;
}
enum { READING = 1, WRITING = 2 };
static _Thread_local int role;
static native_sock watched[2] = {BAD_SOCKET, BAD_SOCKET};
static int close_count, shutdown_count, blocked_writers, blocked_readers, overlap;
static int active[2][2];
#ifdef _WIN32
static int arm_mode, receive_gap, release_receive, writer_dispatch, release_dispatch, lock_attempt, release_lock, dispatched;
static int gap_once, wait_once, hook_errors, mask_replacements;
#endif
static int slot(native_sock s) { return s == watched[0] ? 0 : s == watched[1] ? 1 : -1; }
static void note_io(native_sock s, int writing, int would_block) {
    int i = slot(s);
    if (i < 0) return;
    if (load(&active[i][!writing])) store(&overlap, 1);
    if (writing && would_block) __atomic_fetch_or(&blocked_writers, 1 << i, __ATOMIC_RELEASE);
    if (!writing && would_block) __atomic_fetch_or(&blocked_readers, 1 << i, __ATOMIC_RELEASE);
}
#ifdef _WIN32
static WSAEVENT watched_event;
static PSRWLOCK watched_lock;
static _Thread_local int dispatch_lock, enumerated;
static int event_calls, event_live, fail_event_at, fail_select;
static int WSAAPI probe_send(SOCKET s, const char* b, int n, int flags) {
    int r = send(s, b, n, flags), e = r < 0 ? WSAGetLastError() : 0;
    note_io(s, 1, e == WSAEWOULDBLOCK); if (r < 0) WSASetLastError(e); return r;
}
static int WSAAPI probe_recv(SOCKET s, char* b, int n, int flags) {
    int r = recv(s, b, n, flags), e = r < 0 ? WSAGetLastError() : 0;
    note_io(s, 0, e == WSAEWOULDBLOCK);
    if (load(&arm_mode) && s == watched[0] && role == READING && e == WSAEWOULDBLOCK && !__atomic_exchange_n(&gap_once, 1, __ATOMIC_ACQ_REL)) {
        store(&receive_gap, 1);
        if (!await(&release_receive, 1, 3000)) store(&hook_errors, 1);
    }
    if (r < 0) WSASetLastError(e); return r;
}
static int WSAAPI probe_close(SOCKET s) { if (s == watched[0]) __atomic_add_fetch(&close_count, 1, __ATOMIC_RELAXED); return closesocket(s); }
static int WSAAPI probe_shutdown(SOCKET s, int how) { if (s == watched[0]) __atomic_add_fetch(&shutdown_count, 1, __ATOMIC_RELAXED); return shutdown(s, how); }
static WSAEVENT WSAAPI probe_event(void) {
    event_calls++;
    if (event_calls == fail_event_at) { WSASetLastError(WSAENOBUFS); return WSA_INVALID_EVENT; }
    WSAEVENT e = WSACreateEvent(); if (e != WSA_INVALID_EVENT) event_live++; return e;
}
static BOOL WSAAPI probe_close_event(WSAEVENT e) { BOOL rc = WSACloseEvent(e); if (rc) event_live--; return rc; }
static int WSAAPI probe_select(SOCKET s, WSAEVENT e, long mask) {
    if (fail_select) { WSASetLastError(WSAEACCES); return SOCKET_ERROR; }
    if (load(&arm_mode) && s == watched[0] && mask != (FD_READ | FD_WRITE | FD_CLOSE)) __atomic_add_fetch(&mask_replacements, 1, __ATOMIC_RELAXED);
    return WSAEventSelect(s, e, mask);
}
static DWORD WINAPI probe_wait(DWORD count, const HANDLE* handles, BOOL all, DWORD ms) {
    if (load(&arm_mode) && role == WRITING && count >= 2 && handles[0] == watched_event && !__atomic_exchange_n(&wait_once, 1, __ATOMIC_ACQ_REL)) {
        // Force this waiter to dispatch actual FD_READ after the reader's native attempt has failed.
        store(&writer_dispatch, 1);
        if (!await(&release_dispatch, 1, 3000)) store(&hook_errors, 1);
        dispatch_lock = 1; return WAIT_OBJECT_0;
    }
    return WaitForMultipleObjects(count, handles, all, ms);
}
static void WINAPI probe_lock(PSRWLOCK lock) {
    if (load(&arm_mode) && role == WRITING && dispatch_lock && lock == watched_lock) {
        dispatch_lock = 0; store(&lock_attempt, 1);
        if (!await(&release_lock, 1, 3000)) store(&hook_errors, 1);
    }
    AcquireSRWLockExclusive(lock);
}
static int WSAAPI probe_enumerate(SOCKET s, WSAEVENT e, LPWSANETWORKEVENTS events) {
    int r = WSAEnumNetworkEvents(s, e, events);
    if (load(&arm_mode) && role == WRITING && s == watched[0]) enumerated = 1;
    return r;
}
static void WINAPI probe_unlock(PSRWLOCK lock) {
    ReleaseSRWLockExclusive(lock);
    if (enumerated && lock == watched_lock) { enumerated = 0; store(&dispatched, 1); }
}
#define WSACreateEvent probe_event
#define WSACloseEvent probe_close_event
#define WSAEventSelect probe_select
#define WaitForMultipleObjects probe_wait
#define AcquireSRWLockExclusive probe_lock
#define ReleaseSRWLockExclusive probe_unlock
#define WSAEnumNetworkEvents probe_enumerate
#define closesocket probe_close
#else
static ssize_t probe_send(int s, const void* b, size_t n, int flags) {
    ssize_t r = send(s, b, n, flags); int e = errno; note_io(s, 1, r < 0 && e == EAGAIN); errno = e; return r;
}
static ssize_t probe_recv(int s, void* b, size_t n, int flags) {
    ssize_t r = recv(s, b, n, flags); int e = errno; note_io(s, 0, r < 0 && e == EAGAIN); errno = e; return r;
}
static int probe_close(int s) { if (s == watched[0]) __atomic_add_fetch(&close_count, 1, __ATOMIC_RELAXED); return close(s); }
static int probe_shutdown(int s, int how) { if (s == watched[0]) __atomic_add_fetch(&shutdown_count, 1, __ATOMIC_RELAXED); return shutdown(s, how); }
#define close probe_close
#endif
#define recv probe_recv
#define send probe_send
#define shutdown probe_shutdown
#include "net_fragment.c"

int64_t tn_cancel_new(int64_t wake);
void tn_cancel_signal(int64_t token);
void tn_cancel_release(int64_t token);
int64_t tn_net_split(int64_t handle);
int64_t tn_net_close_half(int64_t handle, int64_t writing);

#ifdef _WIN32
typedef HANDLE thread;
typedef struct { void* (*fn)(void*); void* arg; } trampoline;
static DWORD WINAPI thread_main(LPVOID p) { trampoline t = *(trampoline*)p; free(p); t.fn(t.arg); return 0; }
static thread spawn(void* (*fn)(void*), void* arg) {
    trampoline* p = (trampoline*)malloc(sizeof *p); if (!p) abort(); p->fn = fn; p->arg = arg;
    HANDLE h = CreateThread(0, 0, thread_main, p, 0, 0); if (!h) abort(); return h;
}
static void join(thread t) { WaitForSingleObject(t, INFINITE); CloseHandle(t); }
#else
typedef pthread_t thread;
static thread spawn(void* (*fn)(void*), void* arg) { pthread_t t; if (pthread_create(&t, 0, fn, arg)) abort(); return t; }
static void join(thread t) { pthread_join(t, 0); }
#endif
static const uint8_t loopback[16] = {127, 0, 0, 1};
typedef struct { int64_t listener, client, peer; } pair;
static pair connect_pair(void) {
    pair p; uint8_t a[24];
    p.listener = tn_net_listen(loopback, 4, 0, 0, 8); CHECK(p.listener >= 0, "listen");
    if (p.listener < 0 || tn_net_addr(p.listener, 0, a) != 4) abort();
    p.client = tn_net_connect(loopback, 4, a[16] | a[17] << 8, 0, 2000, 0);
    p.peer = tn_net_accept(p.listener, 2000, 0); CHECK(p.client >= 0 && p.peer >= 0, "connect/accept");
    if (p.client < 0 || p.peer < 0) abort();
    return p;
}
static void watch(pair p) {
    watched[0] = ((tn_net*)(intptr_t)p.client)->s; watched[1] = ((tn_net*)(intptr_t)p.peer)->s;
    store(&close_count, 0); store(&shutdown_count, 0);
}
static void unwatch(void) { watched[0] = watched[1] = BAD_SOCKET; }
static int split(int64_t h) { int64_t r = tn_net_split(h); CHECK(r == 0, "split succeeds"); return r == 0; }
static void small_buffers(int64_t h) {
    tn_net* n = (tn_net*)(intptr_t)h; int size = 32768;
    CHECK(setsockopt(n->s, SOL_SOCKET, SO_SNDBUF, (const char*)&size, sizeof size) == 0, "small send buffer");
    CHECK(setsockopt(n->s, SOL_SOCKET, SO_RCVBUF, (const char*)&size, sizeof size) == 0, "small receive buffer");
}
typedef struct { int64_t h, length, result, token; int seed, writing, done; int* go; } transfer;
static uint8_t pattern(int64_t offset, int seed) { return (uint8_t)((offset * 31 + seed) % 251); }
static void* transfer_main(void* arg) {
    transfer* t = (transfer*)arg; uint8_t b[32768]; int64_t offset = 0;
    role = t->writing ? WRITING : READING;
    if (t->go && !await(t->go, 1, 3000)) { t->result = -1001; store(&t->done, 1); return 0; }
    int i = slot(((tn_net*)(intptr_t)t->h)->s);
    if (i >= 0) store(&active[i][t->writing], 1);
    while (offset < t->length) {
        int64_t j, cap = t->length - offset; if (cap > (int64_t)sizeof b) cap = sizeof b;
        if (t->writing) for (j = 0; j < cap; j++) b[j] = pattern(offset + j, t->seed);
        int64_t r = t->writing ? tn_net_write(t->h, b, cap, 5000, t->token) : tn_net_read(t->h, b, cap, 1500, t->token);
        if (r <= 0) { t->result = r; goto done; }
        if (!t->writing) for (j = 0; j < r; j++) if (b[j] != pattern(offset + j, t->seed)) { t->result = -1002; goto done; }
        offset += r;
    }
    t->result = offset;
done:
    if (i >= 0) store(&active[i][t->writing], 0);
    store(&t->done, 1); return 0;
}
static void pressure(void) {
    pair p = connect_pair(); watch(p); small_buffers(p.client); small_buffers(p.peer);
    if (!split(p.client) || !split(p.peer)) return;
    enum { N = 8 << 20 }; int readers_go = 0;
    transfer a = {.h=p.client, .length=N, .seed=17, .writing=1};
    transfer b = {.h=p.peer, .length=N, .seed=93, .writing=1};
    transfer ar = {.h=p.client, .length=N, .seed=93, .go=&readers_go};
    transfer br = {.h=p.peer, .length=N, .seed=17, .go=&readers_go};
    thread aw = spawn(transfer_main, &a), bw = spawn(transfer_main, &b);
    thread ra = spawn(transfer_main, &ar), rb = spawn(transfer_main, &br);
    CHECK(await(&blocked_writers, 3, 2000), "both directions encounter actual native backpressure before readers start");
    store(&readers_go, 1); join(aw); join(bw); join(ra); join(rb);
    CHECK(a.result == N && b.result == N && ar.result == N && br.result == N, "simultaneous 8 MiB each way has exact lengths and byte patterns");
    CHECK(load(&overlap), "reads overlap live writes on the shared connections");
    printf("pressure_bytes=%lld,%lld,%lld,%lld\n", (long long)a.result, (long long)b.result, (long long)ar.result, (long long)br.result);
    tn_net_close_half(p.client, 1); tn_net_close_half(p.client, 0);
    tn_net_close_half(p.peer, 0); tn_net_close_half(p.peer, 1);
    CHECK(load(&close_count) == 1, "pressure client native close exactly once");
    unwatch(); tn_net_close(p.listener);
}
static void independent_cancel(void) {
    int wake;
    for (wake = 0; wake <= 1; wake++) {
        pair p = connect_pair(); watch(p); small_buffers(p.client);
        if (!split(p.client)) return;
        int64_t token = tn_cancel_new(wake); CHECK(token > 0, "actual runtime cancellation token");
        transfer reader = {.h=p.client, .length=1, .token=token};
        transfer writer = {.h=p.client, .length=2 << 20, .seed=57, .writing=1};
        transfer peer = {.h=p.peer, .length=2 << 20, .seed=57};
        store(&blocked_writers, 0);
        store(&blocked_readers, 0);
        thread r = spawn(transfer_main, &reader), w = spawn(transfer_main, &writer);
        CHECK(await(&blocked_writers, 1, 2000), "writer is blocked independently of reader");
        CHECK(await(&blocked_readers, 1, 1000), "reader reaches actual would-block before cancellation");
        tn_cancel_signal(token); CHECK(await(&reader.done, 1, 300), "read cancellation wakes without stopping writer");
        CHECK(!load(&writer.done), "cancelled reader leaves pressured writer active");
        thread drain = spawn(transfer_main, &peer); join(r); join(w); join(drain);
        CHECK(reader.result == -NE_CANCELLED && writer.result == writer.length && peer.result == peer.length, "one direction cancels, other delivers exact bytes");
        uint8_t byte = 0; CHECK(tn_net_write(p.peer, (const uint8_t*)"q", 1, 1000, 0) == 1, "peer reply after cancellation");
        CHECK(tn_net_read(p.client, &byte, 1, 1000, 0) == 1 && byte == 'q', "read half remains usable with a fresh call");
        printf("independent_cancel_%s=%lld,%lld\n", wake ? "signaled" : "polled", (long long)reader.result, (long long)writer.result);
        tn_cancel_release(token); tn_net_close_half(p.client, 0); tn_net_close_half(p.client, 1);
        CHECK(load(&close_count) == 1, "cancelled direction did not close native connection");
        unwatch(); tn_net_close(p.peer); tn_net_close(p.listener);
    }
}
static void release_orders(void) {
    int writer_first;
    for (writer_first = 0; writer_first <= 1; writer_first++) {
        pair p = connect_pair(); watch(p); if (!split(p.client)) return;
        uint8_t byte = 0;
#ifdef _WIN32
        int events = event_live;
#endif
        CHECK(tn_net_close_half(p.client, writer_first) == 0, "first half close");
        CHECK(load(&close_count) == 0, "first half release retains native socket");
        CHECK(load(&shutdown_count) == writer_first, "only writer release sends FIN");
        if (writer_first) {
            CHECK(tn_net_read(p.peer, &byte, 1, 1000, 0) == 0, "writer release sends peer EOF");
            CHECK(tn_net_write(p.peer, (const uint8_t*)"d", 1, 1000, 0) == 1, "peer writes after observing FIN");
            CHECK(tn_net_read(p.client, &byte, 1, 1000, 0) == 1 && byte == 'd', "remaining reader drains peer data");
        } else {
            CHECK(tn_net_write(p.client, (const uint8_t*)"w", 1, 1000, 0) == 1, "remaining writer sends after reader release");
            CHECK(tn_net_read(p.peer, &byte, 1, 1000, 0) == 1 && byte == 'w', "peer receives surviving writer data");
        }
#ifdef _WIN32
        CHECK(event_live == events, "first half release retains shared events");
#endif
        CHECK(tn_net_close_half(p.client, !writer_first) == 0, "last half close");
        CHECK(load(&close_count) == 1 && load(&shutdown_count) == 1, "both release orders produce one FIN and one native close");
#ifdef _WIN32
        CHECK(event_live == events - 3, "last half releases all three connection events once");
#endif
        printf("release_%s=close%d,shutdown%d\n", writer_first ? "writer_first" : "reader_first", load(&close_count), load(&shutdown_count));
        unwatch(); tn_net_close(p.peer); tn_net_close(p.listener);
    }
}
static void rollback(void) {
#ifdef _WIN32
    int stage;
    for (stage = 0; stage < 2; stage++) {
        pair p = connect_pair(); watch(p); int events = event_live; uint8_t byte;
        if (stage == 0) fail_event_at = event_calls + 2; else fail_select = 1;
        int64_t r = tn_net_split(p.client); int64_t raw = tn_net_last_code(); fail_event_at = fail_select = 0;
        CHECK(r < 0 && raw == (stage == 0 ? WSAENOBUFS : WSAEACCES), "split setup preserves second-event/registration error");
        CHECK(event_live == events && load(&close_count) == 0, "failed split releases provisional events and retains original socket");
        tn_net* n = (tn_net*)(intptr_t)p.client;
        CHECK(n->refs == 1 && !n->split && !n->read_event && !n->write_event, "failed native split leaves one unchanged owner");
        CHECK(tn_net_write(p.client, (const uint8_t*)"r", 1, 1000, 0) == 1, "original stream remains writable after failed native split");
        CHECK(tn_net_read(p.peer, &byte, 1, 1000, 0) == 1 && byte == 'r', "peer receives after split rollback");
        CHECK(tn_net_close(p.client) == 0 && load(&close_count) == 1, "retained original consumed exactly once after rollback");
        unwatch(); tn_net_close(p.peer); tn_net_close(p.listener);
        CHECK(event_live == 0, "rollback case releases all events");
        printf("rollback_stage%d=ok\n", stage);
    }
#else
    printf("rollback=windows_only\n");
#endif
}
static void arm_race(void) {
#ifdef _WIN32
    pair p = connect_pair(); watch(p); small_buffers(p.client); small_buffers(p.peer);
    if (!split(p.client)) return;
    tn_net* n = (tn_net*)(intptr_t)p.client; watched_event = n->ev; watched_lock = &n->io_lock;
    // Fill before borrowing either half; later only its one worker performs that direction's I/O.
    uint8_t filler[32768] = {0}; int64_t filled = 0; int r;
    while ((r = send(n->s, (const char*)filler, sizeof filler, 0)) > 0) filled += r;
    CHECK(r < 0 && WSAGetLastError() == WSAEWOULDBLOCK && filled > 0, "arm race starts with actual send pressure");
    transfer writer = {.h=p.client, .length=1, .seed=113, .writing=1};
    transfer reader = {.h=p.client, .length=1, .seed=29};
    store(&arm_mode, 1); thread w = spawn(transfer_main, &writer);
    CHECK(await(&writer_dispatch, 1, 1000), "writer paused before dispatching raw event");
    thread rd = spawn(transfer_main, &reader);
    CHECK(await(&receive_gap, 1, 1000), "reader paused between native would-block and readiness clear");
    uint8_t incoming = pattern(0, 29);
    CHECK(tn_net_write(p.peer, &incoming, 1, 1000, 0) == 1, "peer supplies raced byte");
    fd_set reads; FD_ZERO(&reads); FD_SET(n->s, &reads); struct timeval timeout = {1, 0};
    CHECK(select(0, &reads, 0, 0, &timeout) == 1, "actual FD_READ pending before dispatcher release");
    store(&release_dispatch, 1); CHECK(await(&lock_attempt, 1, 1000), "other direction attempts dispatcher lock");
    BOOL acquired = TryAcquireSRWLockExclusive(watched_lock);
    CHECK(!acquired, "read attempt holds the short mutex through readiness clear");
    if (acquired) ReleaseSRWLockExclusive(watched_lock);
    store(&release_lock, 1);
    if (acquired) CHECK(await(&dispatched, 1, 1000), "unserialized mutant consumes FD_READ before clear");
    store(&release_receive, 1); CHECK(await(&reader.done, 1, 2200), "raced reader completes within its own budget");
    CHECK(reader.result == 1, "other-direction dispatch cannot erase reader readiness");
    store(&arm_mode, 0);
    int64_t drained = 0;
    while (drained < filled + 1) { int64_t got = tn_net_read(p.peer, filler, sizeof filler, 1500, 0); if (got <= 0) break; drained += got; }
    join(rd); join(w);
    CHECK(writer.result == 1 && drained == filled + 1, "writer resumes independently when peer drains pressure");
    CHECK(!load(&mask_replacements) && !load(&hook_errors), "persistent masks and forced interposition gates preserved");
    printf("forced_arm=reader%lld,writer%lld,dispatch%d,mask_replacements%d\n", (long long)reader.result, (long long)writer.result, load(&dispatched), load(&mask_replacements));
    tn_net_close_half(p.client, 1); tn_net_close_half(p.client, 0);
    unwatch(); tn_net_close(p.peer); tn_net_close(p.listener);
#else
    printf("forced_arm=windows_only_independent_poll_on_linux\n");
#endif
}
int main(int argc, char** argv) {
    setvbuf(stdout, 0, _IONBF, 0); if (argc != 2) return 2;
    if (!strcmp(argv[1], "pressure")) pressure();
    else if (!strcmp(argv[1], "cancel")) independent_cancel();
    else if (!strcmp(argv[1], "release")) release_orders();
    else if (!strcmp(argv[1], "rollback")) rollback();
    else if (!strcmp(argv[1], "arm")) arm_race();
    else return 2;
    printf("failures=%d\n", load(&failures)); return load(&failures) != 0;
}
