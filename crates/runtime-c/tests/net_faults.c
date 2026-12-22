/* Test-only syscall interposition: the production fragment is included without adding runtime hooks. */
#define _GNU_SOURCE 1
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <stdarg.h>
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#include <mswsock.h>
#else
#include <unistd.h>
#include <fcntl.h>
#include <pthread.h>
#include <time.h>
#include <sys/socket.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#endif

enum { NONE, ALLOC, EVENT, NONBLOCK, INHERIT, GET_FLAGS, REUSE, NODELAY, CLOSE_EVENT, START_FAIL, START_RACE,
       ACCEPT_SOCKET, EXTENSION, ACCEPT_CALL, ACCEPT_CONTEXT, ACCEPT_WAIT };
static int fault, cleanup_error, sockets, events, allocations, socket_calls, close_calls, failures;
#define INC(x) __atomic_add_fetch(&(x), 1, __ATOMIC_RELAXED)
#define DEC(x) __atomic_sub_fetch(&(x), 1, __ATOMIC_RELAXED)
#define CHECK(c, msg) do { if (!(c)) { printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, msg); failures++; } } while (0)
enum { INTR_NONE, INTR_CONNECT, INTR_ACCEPT, INTR_READ, INTR_WRITE };
static int intr_op, intr_left, intr_calls, intr_fake_clock, intr_prefix, intr_sent, intr_cancel_after, intr_cancelled;
static int64_t intr_now;
#ifdef _WIN32
typedef SOCKET fault_sock;
typedef int fault_size;
typedef int fault_count;
typedef int fault_addrlen;
#define FAULT_API WSAAPI
#define NATIVE_INTR WSAEINTR
static void interrupt_error(void) { WSASetLastError(NATIVE_INTR); }
#else
typedef int fault_sock;
typedef size_t fault_size;
typedef ssize_t fault_count;
typedef socklen_t fault_addrlen;
#define FAULT_API
#define NATIVE_INTR EINTR
static void interrupt_error(void) { errno = NATIVE_INTR; }
#endif
static int interrupted(int op) {
    if (intr_op != op || intr_left == 0 || (op == INTR_WRITE && intr_prefix && !intr_sent)) return 0;
    intr_left--; intr_calls++;
    if (intr_fake_clock) intr_now += 10000000;
    if (intr_cancel_after && intr_calls >= intr_cancel_after) intr_cancelled = 1;
    interrupt_error(); return 1;
}
static void* fault_calloc(size_t n, size_t size) {
    void* p;
    if (fault == ALLOC) { errno = ENOMEM; return 0; }
    p = calloc(n, size); if (p) INC(allocations); return p;
}
static void fault_free(void* p) { if (p) DEC(allocations); free(p); }
#ifdef _WIN32
static int startup_calls, startup_ready, early_calls;
static int pending_accept, settled_accept, cancelled_accept;
static LPFN_ACCEPTEX real_accept_ex;
static HANDLE entered, release_start, early_socket;
static int WSAAPI fault_startup(WORD version, LPWSADATA data) {
    INC(startup_calls);
    if (fault == START_RACE) { SetEvent(entered); WaitForSingleObject(release_start, 5000); }
    if (fault == START_FAIL) { WSASetLastError(WSAEINVAL); return WSASYSNOTREADY; }
    int rc = WSAStartup(version, data);
    if (!rc) __atomic_store_n(&startup_ready, 1, __ATOMIC_RELEASE);
    return rc;
}
static SOCKET WSAAPI fault_socket(int family, int type, int protocol) {
    INC(socket_calls);
    if (!__atomic_load_n(&startup_ready, __ATOMIC_ACQUIRE)) { INC(early_calls); if (early_socket) SetEvent(early_socket); }
    SOCKET s = socket(family, type, protocol);
    if (s != INVALID_SOCKET) { DWORD flags = 0; INC(sockets); CHECK(GetHandleInformation((HANDLE)s, &flags) && !(flags & HANDLE_FLAG_INHERIT), "socket noninheritable at birth"); }
    return s;
}
static SOCKET WSAAPI fault_wsasocket(int family, int type, int protocol, LPWSAPROTOCOL_INFOW info, GROUP group, DWORD flags) {
    INC(socket_calls);
    if (!__atomic_load_n(&startup_ready, __ATOMIC_ACQUIRE)) { INC(early_calls); if (early_socket) SetEvent(early_socket); }
    if (fault == ACCEPT_SOCKET) { WSASetLastError(WSAENOBUFS); return INVALID_SOCKET; }
    SOCKET s = WSASocketW(family, type, protocol, info, group, flags);
    if (s != INVALID_SOCKET) { DWORD actual = 0; INC(sockets); CHECK(GetHandleInformation((HANDLE)s, &actual) && !(actual & HANDLE_FLAG_INHERIT), "WSASocketW noninheritable at birth"); }
    return s;
}
static BOOL PASCAL fault_accept_ex(SOCKET listener, SOCKET accepted, PVOID buffer, DWORD receive, DWORD local, DWORD remote, LPDWORD bytes, LPOVERLAPPED ov) {
    DWORD flags = 0;
    CHECK(GetHandleInformation((HANDLE)accepted, &flags) && !(flags & HANDLE_FLAG_INHERIT), "AcceptEx receives noninheritable socket");
    if (interrupted(INTR_ACCEPT)) return FALSE;
    if (fault == ACCEPT_CALL) { WSASetLastError(WSAEACCES); return FALSE; }
    BOOL rc = real_accept_ex(listener, accepted, buffer, receive, local, remote, bytes, ov);
    if (!rc && WSAGetLastError() == ERROR_IO_PENDING) pending_accept++;
    return rc;
}
static int WSAAPI fault_ioctl(SOCKET s, DWORD code, LPVOID in, DWORD inlen, LPVOID out, DWORD outlen, LPDWORD bytes, LPWSAOVERLAPPED ov, LPWSAOVERLAPPED_COMPLETION_ROUTINE callback) {
    if (fault == EXTENSION) { WSASetLastError(WSAEOPNOTSUPP); return SOCKET_ERROR; }
    int rc = WSAIoctl(s, code, in, inlen, out, outlen, bytes, ov, callback);
    if (!rc && code == SIO_GET_EXTENSION_FUNCTION_POINTER) {
        memcpy(&real_accept_ex, out, sizeof real_accept_ex);
        LPFN_ACCEPTEX wrapped = fault_accept_ex; memcpy(out, &wrapped, sizeof wrapped);
    }
    return rc;
}
static BOOL WSAAPI fault_overlapped_result(SOCKET s, LPWSAOVERLAPPED ov, LPDWORD bytes, BOOL wait, LPDWORD flags) {
    BOOL rc = WSAGetOverlappedResult(s, ov, bytes, wait, flags);
    if (pending_accept && (rc || WSAGetLastError() != WSA_IO_INCOMPLETE)) { pending_accept--; settled_accept++; }
    return rc;
}
static BOOL WINAPI fault_cancel_io(HANDLE h, LPOVERLAPPED ov) {
    cancelled_accept++;
    CHECK(pending_accept == 1, "cancel targets a live accept request");
    return CancelIoEx(h, ov);
}
static DWORD WINAPI fault_wait(DWORD count, const HANDLE* handles, BOOL all, DWORD ms) {
    if (fault == ACCEPT_WAIT && pending_accept) { SetLastError(ERROR_INVALID_HANDLE); return WAIT_FAILED; }
    return WaitForMultipleObjects(count, handles, all, ms);
}
static SOCKET WSAAPI fault_accept(SOCKET s, struct sockaddr* a, int* len) {
    if (interrupted(INTR_ACCEPT)) return INVALID_SOCKET;
    SOCKET n = accept(s, a, len);
    if (n != INVALID_SOCKET) { DWORD flags = 0; INC(sockets); CHECK(GetHandleInformation((HANDLE)n, &flags) && !(flags & HANDLE_FLAG_INHERIT), "accept noninheritable at birth"); }
    return n;
}
static int WSAAPI fault_close(SOCKET s) {
    INC(close_calls); int rc = closesocket(s); if (!rc) DEC(sockets);
    if (!rc && cleanup_error) { WSASetLastError(WSAENOTSOCK); return SOCKET_ERROR; }
    return rc;
}
static WSAEVENT WSAAPI fault_event(void) {
    if (fault == EVENT) { WSASetLastError(WSAENOBUFS); return WSA_INVALID_EVENT; }
    WSAEVENT e = WSACreateEvent(); if (e != WSA_INVALID_EVENT) INC(events); return e;
}
static BOOL WSAAPI fault_close_event(WSAEVENT e) {
    CHECK(pending_accept == 0, "accept settled before event is released");
    BOOL rc = WSACloseEvent(e); if (rc) DEC(events);
    if (fault == CLOSE_EVENT) { WSASetLastError(WSAEINVAL); return FALSE; }
    return rc;
}
static int WSAAPI fault_nonblock(SOCKET s, long cmd, u_long* arg) {
    if (fault == NONBLOCK) { WSASetLastError(WSAEINVAL); return SOCKET_ERROR; }
    return ioctlsocket(s, cmd, arg);
}
static BOOL WINAPI fault_inherit(HANDLE h, DWORD mask, DWORD flags) {
    if (fault == INHERIT) { SetLastError(ERROR_ACCESS_DENIED); return FALSE; }
    return SetHandleInformation(h, mask, flags);
}
static int WSAAPI fault_option(SOCKET s, int level, int option, const char* data, int size) {
    if (fault == ACCEPT_CONTEXT && option == SO_UPDATE_ACCEPT_CONTEXT) { WSASetLastError(WSAEACCES); return SOCKET_ERROR; }
    if (fault == REUSE || (fault == NODELAY && option == TCP_NODELAY)) { WSASetLastError(WSAEACCES); return SOCKET_ERROR; }
    return setsockopt(s, level, option, data, size);
}
#define WSAStartup fault_startup
#define WSASocketW fault_wsasocket
#define WSAIoctl fault_ioctl
#define WSAGetOverlappedResult fault_overlapped_result
#define CancelIoEx fault_cancel_io
#define WaitForMultipleObjects fault_wait
#define WSACreateEvent fault_event
#define WSACloseEvent fault_close_event
#define ioctlsocket fault_nonblock
#define SetHandleInformation fault_inherit
#define closesocket fault_close
#else
static int fault_socket(int family, int type, int protocol) {
    INC(socket_calls); int s = socket(family, type, protocol);
    if (s >= 0) { INC(sockets); CHECK(fcntl(s, F_GETFD) & FD_CLOEXEC, "socket noninheritable at birth"); }
    return s;
}
static int fault_accept(int s, struct sockaddr* a, socklen_t* len) {
    if (interrupted(INTR_ACCEPT)) return -1;
    int n = accept(s, a, len); if (n >= 0) INC(sockets); return n;
}
static int fault_accept4(int s, struct sockaddr* a, socklen_t* len, int flags) {
    if (interrupted(INTR_ACCEPT)) return -1;
    int n = accept4(s, a, len, flags);
    if (n >= 0) { INC(sockets); CHECK(fcntl(n, F_GETFD) & FD_CLOEXEC, "accept4 noninheritable at birth"); }
    return n;
}
static int fault_close(int s) {
    INC(close_calls); int rc = close(s); if (!rc) DEC(sockets);
    if (!rc && cleanup_error) { errno = EBADF; return -1; }
    return rc;
}
static int fault_fcntl(int s, int cmd, ...) {
    va_list args; int value;
    if ((fault == GET_FLAGS && cmd == F_GETFL) || (fault == NONBLOCK && cmd == F_SETFL) || (fault == INHERIT && cmd == F_SETFD)) { errno = EACCES; return -1; }
    if (cmd == F_GETFL) return fcntl(s, cmd);
    va_start(args, cmd); value = va_arg(args, int); va_end(args); return fcntl(s, cmd, value);
}
static int fault_option(int s, int level, int option, const void* data, socklen_t size) {
    if (fault == REUSE || (fault == NODELAY && option == TCP_NODELAY)) { errno = EACCES; return -1; }
    return setsockopt(s, level, option, data, size);
}
static int fault_poll(struct pollfd* fds, nfds_t count, int timeout) {
    if ((intr_fake_clock || intr_cancel_after) && interrupted(INTR_CONNECT)) return -1;
    return poll(fds, count, timeout);
}
#define poll fault_poll
#define fcntl fault_fcntl
#define close fault_close
#define accept4 fault_accept4
#endif
static int FAULT_API fault_connect(fault_sock s, const struct sockaddr* a, fault_addrlen len) {
#ifdef _WIN32
    if (interrupted(INTR_CONNECT)) return SOCKET_ERROR;
    return connect(s, a, len);
#else
    // POSIX EINTR leaves the request alive: initiate it, then interrupt the observation.
    int r = connect(s, a, len), error = errno;
    if ((r == 0 || error == EINPROGRESS) && interrupted(INTR_CONNECT)) return -1;
    errno = error; return r;
#endif
}
static fault_count FAULT_API fault_recv(fault_sock s, void* data, fault_size len, int flags) {
    if (interrupted(INTR_READ)) return -1;
    return recv(s, (char*)data, len, flags);
}
static fault_count FAULT_API fault_send(fault_sock s, const void* data, fault_size len, int flags) {
    if (interrupted(INTR_WRITE)) return -1;
    if (intr_op == INTR_WRITE && intr_prefix && !intr_sent && len > 3) len = 3;
    fault_count r = send(s, (const char*)data, len, flags);
    if (intr_op == INTR_WRITE && r > 0) intr_sent += (int)r;
    return r;
}
#define connect fault_connect
#define recv fault_recv
#define send fault_send
#define socket fault_socket
#define accept fault_accept
#define setsockopt fault_option
#define calloc fault_calloc
#define free fault_free
#include "net_fragment.c"

void tn_gc_blocking_call(void (*fn)(void*), void* arg) { fn(arg); }
int64_t tn_cancel_wait_handle(int64_t token) { (void)token; return 0; }
int64_t tn_cancel_is_set(int64_t token) { return token == 1 && intr_cancelled; }
int64_t tn_clock_monotonic_ns(void) {
    if (intr_fake_clock) return intr_now;
#ifdef _WIN32
    LARGE_INTEGER n, f; QueryPerformanceCounter(&n); QueryPerformanceFrequency(&f);
    return n.QuadPart / f.QuadPart * 1000000000LL + n.QuadPart % f.QuadPart * 1000000000LL / f.QuadPart;
#else
    struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec * 1000000000LL + t.tv_nsec;
#endif
}
static const uint8_t lo[16] = {127, 0, 0, 1};
static int port_of(int64_t h) { uint8_t a[24]; if (tn_net_addr(h, 0, a) < 0) return 0; return a[16] | a[17] << 8; }
static void close_handle(int64_t h) { if (h >= 0) tn_net_close(h); }
static void setup_failures(void) {
#ifdef _WIN32
    int cases[] = {ALLOC, EVENT, NONBLOCK, INHERIT, REUSE, NODELAY};
#else
    int cases[] = {ALLOC, GET_FLAGS, NONBLOCK, INHERIT, REUSE, NODELAY};
#endif
    size_t i; int op;
    for (i = 0; i < sizeof cases / sizeof cases[0]; i++) for (op = 0; op < 3; op++) {
        int64_t l = -1, c = -1, r; int before_close, raw, expected;
        // Reuse is configured only on listeners; NODELAY only on connected/accepted sockets.
        if ((cases[i] == REUSE && op != 0) || (cases[i] == NODELAY && op == 0)) continue;
        fault = NONE;
        if (op) { l = tn_net_listen(lo, 4, 0, 0, 8); CHECK(l >= 0, "listener setup"); }
        if (op == 2) { c = tn_net_connect(lo, 4, port_of(l), 0, 1000, 0); CHECK(c >= 0, "client setup"); }
        before_close = close_calls; fault = cases[i];
        r = op == 0 ? tn_net_listen(lo, 4, 0, 0, 8) : op == 1 ? tn_net_connect(lo, 4, port_of(l), 0, 1000, 0) : tn_net_accept(l, 1000, 0);
        raw = (int)tn_net_last_code();
        expected = fault == ALLOC ? ENOMEM :
#ifdef _WIN32
            fault == EVENT ? WSAENOBUFS : fault == INHERIT ? ERROR_ACCESS_DENIED : fault == REUSE || fault == NODELAY ? WSAEACCES : WSAEINVAL;
#else
            EACCES;
#endif
        printf("setup stage=%d op=%d result=%lld raw=%d\n", fault, op, (long long)r, raw);
        CHECK(r < 0, "setup failure must be returned");
        CHECK(raw == expected, "original setup error must be preserved");
        CHECK(close_calls == before_close + 1, "failed setup closes its socket exactly once");
        fault = NONE; close_handle(r); close_handle(c); close_handle(l);
        CHECK(sockets == 0 && events == 0 && allocations == 0, "setup failure leaves no owned resource");
    }
    // The primary error must survive even if releasing the partially built wrapper also reports an error.
    int64_t l = tn_net_listen(lo, 4, 0, 0, 8), r;
    CHECK(l >= 0, "listener for cleanup error"); if (l < 0) return;
    fault = NODELAY; cleanup_error = 1;
    r = tn_net_connect(lo, 4, port_of(l), 0, 1000, 0);
    CHECK(r == -NE_DENIED, "cleanup does not replace the primary error category");
#ifdef _WIN32
    CHECK(tn_net_last_code() == WSAEACCES, "cleanup does not replace the primary native code");
#else
    CHECK(tn_net_last_code() == EACCES, "cleanup does not replace the primary native code");
#endif
    fault = NONE; cleanup_error = 0; close_handle(r); close_handle(l);
    CHECK(sockets == 0 && events == 0 && allocations == 0, "failed cleanup releases all owned resources");
#ifdef _WIN32
    // Each AcceptEx-only setup stage rolls back without publishing an owning handle.
    int accept_cases[] = {ACCEPT_SOCKET, EXTENSION, ACCEPT_CALL, ACCEPT_CONTEXT, ACCEPT_WAIT};
    for (i = 0; i < sizeof accept_cases / sizeof accept_cases[0]; i++) {
        fault = NONE; l = tn_net_listen(lo, 4, 0, 0, 8);
        CHECK(l >= 0, "AcceptEx failure listener");
        int64_t client = -1;
        if (accept_cases[i] == ACCEPT_CONTEXT) client = tn_net_connect(lo, 4, port_of(l), 0, 1000, 0);
        int before = close_calls, settled = settled_accept, cancelled = cancelled_accept;
        fault = accept_cases[i]; r = tn_net_accept(l, 1000, 0);
        CHECK(r < 0, "AcceptEx stage error returned");
        int raw = fault == ACCEPT_SOCKET ? WSAENOBUFS : fault == EXTENSION ? WSAEOPNOTSUPP : fault == ACCEPT_WAIT ? ERROR_INVALID_HANDLE : WSAEACCES;
        CHECK(tn_net_last_code() == raw, "AcceptEx original setup error preserved");
        CHECK(close_calls == before + (fault == ACCEPT_SOCKET || fault == EXTENSION ? 0 : 1), "AcceptEx rollback closes exactly what it acquired");
        if (fault == ACCEPT_WAIT) CHECK(settled_accept == settled + 1 && cancelled_accept == cancelled + 1, "failed wait cancels and settles before returning");
        printf("accept_stage=%d result=%lld raw=%lld pending=%d\n", fault, (long long)r, (long long)tn_net_last_code(), pending_accept);
        fault = NONE; close_handle(r); close_handle(client); close_handle(l);
        CHECK(sockets == 0 && events == 0 && allocations == 0 && pending_accept == 0, "AcceptEx stage leaves no resources");
    }
    l = tn_net_listen(lo, 4, 0, 0, 8);
    int settled = settled_accept, cancelled = cancelled_accept;
    CHECK(tn_net_accept(l, 10, 0) == -NE_TIMEDOUT, "pending AcceptEx timeout");
    CHECK(settled_accept == settled + 1 && cancelled_accept == cancelled + 1 && pending_accept == 0, "timed out accept fully settled");
    int64_t client = tn_net_connect(lo, 4, port_of(l), 0, 1000, 0);
    r = tn_net_accept(l, 1000, 0);
    CHECK(client >= 0 && r >= 0, "listener accepts again after pending timeout");
    close_handle(r); close_handle(client); close_handle(l);
#endif
}
static void close_errors(void) {
    int64_t h = tn_net_listen(lo, 4, 0, 0, 8), r; int before;
    CHECK(h >= 0, "listener for close error"); if (h < 0) return;
    fault_close(((tn_net*)(intptr_t)h)->s); before = close_calls;
    r = tn_net_close(h);
    CHECK(r < 0 && tn_net_last_code() != 0, "close must report invalid native socket");
    CHECK(close_calls == before + 1, "close error is not retried");
    CHECK(events == 0 && allocations == 0, "close error still releases event and wrapper");
    // Invalidate only the native listener, retaining the wrapper until the synchronous accept ends.
    // No borrowing owner is moved or freed underneath an in-flight operation.
    h = tn_net_listen(lo, 4, 0, 0, 8);
    CHECK(h >= 0, "listener for native accept rejection");
    fault_close(((tn_net*)(intptr_t)h)->s);
    r = tn_net_accept(h, 100, 0);
    CHECK(r < 0 && r != -NE_TIMEDOUT, "accept rejects native-closed listener");
#ifdef _WIN32
    CHECK(tn_net_last_code() == WSAENOTSOCK, "native accept rejection preserves WSAENOTSOCK");
#else
    CHECK(tn_net_last_code() == EBADF, "native accept rejection preserves EBADF");
#endif
    printf("native_closed_accept=%lld raw=%lld\n", (long long)r, (long long)tn_net_last_code());
    tn_net_close(h);
    int64_t listener = tn_net_listen(lo, 4, 0, 0, 8);
    int64_t client = tn_net_connect(lo, 4, port_of(listener), 0, 1000, 0);
    int64_t peer = tn_net_accept(listener, 1000, 0); uint8_t byte;
    CHECK(client >= 0 && peer >= 0, "connected pair for reset");
    if (client >= 0 && peer >= 0) {
        // Native-only abortive close exercises reset; no linger option is exposed by std.net.
        struct linger abortive = {1, 0};
        CHECK(setsockopt(((tn_net*)(intptr_t)peer)->s, SOL_SOCKET, SO_LINGER, (const char*)&abortive, sizeof abortive) == 0, "configure native abortive peer");
        tn_net_close(peer); peer = -1;
        r = tn_net_read(client, &byte, 1, 1000, 0);
        CHECK(r == -NE_RESET || r == -NE_ABORTED, "reset is a connection error, never EOF or timeout");
        printf("peer_reset=%lld raw=%lld\n", (long long)r, (long long)tn_net_last_code());
        r = tn_net_write(client, (const uint8_t*)"x", 1, 1000, 0);
        CHECK(r == -NE_RESET || r == -NE_ABORTED || r == -NE_NOTCONN, "write after reset returns connection failure without SIGPIPE");
    }
    close_handle(peer); close_handle(client); close_handle(listener);
#ifdef _WIN32
    h = tn_net_listen(lo, 4, 0, 0, 8); fault = CLOSE_EVENT; r = tn_net_close(h); fault = NONE;
    CHECK(r < 0, "event close error is returned");
    CHECK(sockets == 0 && events == 0 && allocations == 0, "event close error releases owned resources");
#endif
}
static void arm_interrupts(int op, int clock, int prefix, int cancel_after) {
    intr_op = op; intr_left = 7; intr_calls = 0; intr_now = 0;
    intr_fake_clock = clock; intr_prefix = prefix; intr_sent = 0;
    intr_cancel_after = cancel_after; intr_cancelled = 0;
}
static void clear_interrupts(void) { intr_op = INTR_NONE; intr_fake_clock = intr_cancelled = 0; }
static void interrupted_calls(void) {
    int op, mode;
    // Success after interruption, deadline after repeated interruption, cancellation, then prefix cases.
    for (op = INTR_CONNECT; op <= INTR_WRITE; op++) for (mode = 0; mode < 3; mode++) {
        int64_t l = tn_net_listen(lo, 4, 0, 0, 8), c = -1, peer = -1, r;
        uint8_t bytes[8] = {0}; int injected, elapsed;
        CHECK(l >= 0, "listener for interrupted operation"); if (l < 0) return;
        if (op != INTR_CONNECT) c = tn_net_connect(lo, 4, port_of(l), 0, 1000, 0);
        if (op >= INTR_READ) peer = tn_net_accept(l, 1000, 0);
        if (op == INTR_READ) CHECK(tn_net_write(peer, (const uint8_t*)"abcdefgh", 8, 1000, 0) == 8, "queue data before interrupted read");
        arm_interrupts(op, mode == 1, 0, mode == 2 ? 2 : 0);
        r = op == INTR_CONNECT ? tn_net_connect(lo, 4, port_of(l), 0, mode == 1 ? 30 : 1000, mode == 2 ? 1 : 0) :
            op == INTR_ACCEPT ? tn_net_accept(l, mode == 1 ? 30 : 1000, mode == 2 ? 1 : 0) :
            op == INTR_READ ? tn_net_read(c, bytes, 8, mode == 1 ? 30 : 1000, mode == 2 ? 1 : 0) :
            tn_net_write(c, (const uint8_t*)"abcdefgh", 8, mode == 1 ? 30 : 1000, mode == 2 ? 1 : 0);
        injected = intr_calls; elapsed = (int)(intr_now / 1000000); clear_interrupts();
        if (mode == 1) CHECK(r == -NE_TIMEDOUT && injected == 3 && elapsed == 30, "interruption retries retain the original 30 ms budget");
        else if (mode == 2) CHECK(r == -NE_CANCELLED && injected == 2, "interruption retry rechecks cancellation before consuming bytes");
        else CHECK((op <= INTR_ACCEPT ? r >= 0 : r == 8) && injected > 0, "interrupted TCP operation retries to success");
        printf("interrupted op=%d mode=%d result=%lld injections=%d elapsed=%d\n", op, mode, (long long)r, injected, elapsed);
        if (op == INTR_READ) {
            if (mode == 0) CHECK(memcmp(bytes, "abcdefgh", 8) == 0, "retry reads the queued bytes intact");
            else CHECK(tn_net_read(c, bytes, 8, 100, 0) == 8 && memcmp(bytes, "abcdefgh", 8) == 0, "stopped interrupted read leaves queued data untouched");
        }
        if (op == INTR_WRITE) {
            int64_t n = tn_net_read(peer, bytes, 8, 30, 0);
            CHECK(mode == 0 ? n == 8 && memcmp(bytes, "abcdefgh", 8) == 0 : n == -NE_TIMEDOUT, "interrupted write neither duplicates nor sends bytes after stop");
        }
        if (op <= INTR_ACCEPT && r >= 0) close_handle(r);
        close_handle(peer); close_handle(c); close_handle(l);
        CHECK(sockets == 0 && events == 0 && allocations == 0, "interrupted operation releases every acquired resource");
    }
    for (mode = 0; mode < 3; mode++) {
        int64_t l = tn_net_listen(lo, 4, 0, 0, 8), c = tn_net_connect(lo, 4, port_of(l), 0, 1000, 0);
        int64_t peer = tn_net_accept(l, 1000, 0), r; uint8_t bytes[8] = {0};
        arm_interrupts(INTR_WRITE, mode == 1, 1, mode == 2 ? 2 : 0);
        r = tn_net_write(c, (const uint8_t*)"abcdefgh", 8, mode == 1 ? 30 : 1000, mode == 2 ? 1 : 0);
        int injected = intr_calls; clear_interrupts();
        CHECK(mode == 0 ? r == 8 && injected == 7 : r == 3 && injected == (mode == 1 ? 3 : 2), "retry preserves accepted prefix and original deadline/cancellation");
        int64_t n = 0;
        while (n < r) { int64_t got = tn_net_read(peer, bytes + n, r - n, 100, 0); if (got <= 0) break; n += got; }
        CHECK(n == r && n > 0 && memcmp(bytes, "abcdefgh", (size_t)n) == 0, "receiver sees exactly the reported prefix, without duplication or skipped bytes");
        CHECK(tn_net_read(peer, bytes, 1, 10, 0) == -NE_TIMEDOUT, "no unreported bytes follow interrupted write prefix");
        printf("interrupted prefix mode=%d result=%lld injections=%d received=%lld\n", mode, (long long)r, injected, (long long)n);
        close_handle(peer); close_handle(c); close_handle(l);
        CHECK(sockets == 0 && events == 0 && allocations == 0, "interrupted prefix releases every resource");
    }
}
#ifdef _WIN32
static DWORD WINAPI listen_thread(LPVOID p) { *(int64_t*)p = tn_net_listen(lo, 4, 0, 0, 8); return 0; }
static void startup_race(void) {
    int64_t a = -1, b = -1; HANDLE first, second; DWORD early;
    entered = CreateEventW(0, TRUE, FALSE, 0); release_start = CreateEventW(0, TRUE, FALSE, 0); early_socket = CreateEventW(0, TRUE, FALSE, 0);
    fault = START_RACE; first = CreateThread(0, 0, listen_thread, &a, 0, 0);
    CHECK(WaitForSingleObject(entered, 2000) == WAIT_OBJECT_0, "first thread entered startup");
    second = CreateThread(0, 0, listen_thread, &b, 0, 0); early = WaitForSingleObject(early_socket, 100);
    SetEvent(release_start); WaitForSingleObject(first, 5000); WaitForSingleObject(second, 5000);
    CHECK(early == WAIT_TIMEOUT && early_calls == 0, "second caller cannot create a socket before startup completes");
    CHECK(startup_calls == 1 && a >= 0 && b >= 0, "startup publishes success once to both callers");
    fault = NONE; close_handle(a); close_handle(b);
    CloseHandle(first); CloseHandle(second); CloseHandle(entered); CloseHandle(release_start); CloseHandle(early_socket);
}
static void startup_failure(void) {
    int64_t h; fault = START_FAIL; h = tn_net_listen(lo, 4, 0, 0, 8);
    CHECK(h < 0 && tn_net_last_code() == WSASYSNOTREADY, "startup returns its direct error, not WSAGetLastError");
    CHECK(socket_calls == 0, "failed startup performs no socket call");
    fault = NONE; h = tn_net_listen(lo, 4, 0, 0, 8);
    CHECK(h >= 0 && startup_calls == 2, "a later caller can retry failed startup"); close_handle(h);
}
#endif
int main(int argc, char** argv) {
    setvbuf(stdout, 0, _IONBF, 0);
    if (argc != 2) return 2;
#ifdef _WIN32
    if (!strcmp(argv[1], "startup-race")) startup_race();
    else if (!strcmp(argv[1], "startup-failure")) startup_failure();
    else
#endif
    if (!strcmp(argv[1], "setup")) setup_failures();
    else if (!strcmp(argv[1], "close")) close_errors();
    else if (!strcmp(argv[1], "interrupted")) interrupted_calls();
    else return 2;
    CHECK(sockets == 0 && events == 0 && allocations == 0, "case leaves no resources");
    printf("failures=%d\n", failures); return failures != 0;
}
