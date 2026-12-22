/* The runtime fragment of `std.net` (Phase 51 section 2.24 and 2.25; design docs/design/net-provider-design.md).
   A thin blocking bridge over BSD sockets and Winsock: poll (Linux) or WSAEventSelect with
   WaitForMultipleObjects (Windows), one wait per blocking call on the socket and the cancellation token
   together. Compiled to its own object and linked when a non-stdlib source names the module or a .net member.
   It uses four exports of the runtime: tn_gc_blocking_call, tn_cancel_wait_handle, tn_cancel_is_set and
   tn_clock_monotonic_ns.

   Every result is an i64: a value (a handle, a byte count, a family) is >= 0, an error is -(code), with the
   codes of `NetError` in declaration order (1 InvalidInput ... 15 Unsupported, 99 Other) and the raw system
   code of an Other in tn_net_last_code. */
#ifndef _GNU_SOURCE
#define _GNU_SOURCE 1
#endif
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <limits.h>
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
#include <mswsock.h>
#else
#include <fcntl.h>
#include <poll.h>
#include <unistd.h>
#include <sys/socket.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <arpa/inet.h>
#endif

void tn_gc_blocking_call(void (*fn)(void*), void* arg);
int64_t tn_cancel_wait_handle(int64_t token);
int64_t tn_cancel_is_set(int64_t token);
int64_t tn_clock_monotonic_ns(void);

enum {
    NE_INVALID = 1, NE_STATE = 2, NE_INUSE = 3, NE_NOTAVAIL = 4, NE_REFUSED = 5, NE_RESET = 6, NE_ABORTED = 7,
    NE_NOTCONN = 8, NE_TIMEDOUT = 9, NE_CANCELLED = 10, NE_HOSTUNREACH = 11, NE_NETUNREACH = 12, NE_DENIED = 13,
    NE_TOOBIG = 14, NE_UNSUPPORTED = 15, NE_OTHER = 99
};
#define TN_NET_SEND_CAP 65536
#if defined(_WIN32) && defined(TCP_FASTOPEN)
#define TN_NET_FAST_OPEN_WINDOWS 1
#elif defined(__linux__) && defined(MSG_FASTOPEN)
#define TN_NET_FAST_OPEN_LINUX 1
#endif
static int64_t tn_net_fail(int e);

#ifdef _WIN32
typedef SOCKET tn_sock;
#define TN_BAD INVALID_SOCKET
typedef struct tn_net { tn_sock s; WSAEVENT ev; int refs, split, async_armed; SRWLOCK io_lock; WSAEVENT read_event, write_event; uint16_t packet_info_port; LPFN_WSARECVMSG recvmsg; } tn_net;
#define TN_WOULD WSAEWOULDBLOCK
#define TN_INTR WSAEINTR
static int tn_net_err(void) { return WSAGetLastError(); }
static __declspec(thread) int tn_net_last;
#define TN_RD (FD_READ | FD_CLOSE)
#define TN_WR (FD_WRITE | FD_CLOSE)
#define TN_AC FD_ACCEPT
#define TN_CN FD_CONNECT
static int tn_net_map(int e) {
    switch (e) {
    case WSAECONNREFUSED: return NE_REFUSED;
    case WSAECONNRESET: return NE_RESET;
    case WSAECONNABORTED: return NE_ABORTED;
    case WSAEADDRINUSE: return NE_INUSE;
    case WSAEADDRNOTAVAIL: return NE_NOTAVAIL;
    case WSAENOTCONN: case WSAESHUTDOWN: return NE_NOTCONN;
    case WSAETIMEDOUT: return NE_TIMEDOUT;
    case WSAEHOSTUNREACH: case WSAEHOSTDOWN: return NE_HOSTUNREACH;
    case WSAENETUNREACH: case WSAENETDOWN: return NE_NETUNREACH;
    case WSAEACCES: return NE_DENIED;
    case WSAEMSGSIZE: return NE_TOOBIG;
    case WSAEAFNOSUPPORT: case WSAEPROTONOSUPPORT: case WSAEOPNOTSUPP: case WSAENOPROTOOPT: return NE_UNSUPPORTED;
    case WSAEINVAL: return NE_INVALID;
    default: return NE_OTHER;
    }
}
static BOOL CALLBACK tn_net_startup(PINIT_ONCE once, PVOID parameter, PVOID* context) {
    WSADATA data; int* error = (int*)parameter;
    (void)once; (void)context;
    *error = WSAStartup(MAKEWORD(2, 2), &data);
    return *error == 0;
}
static int64_t tn_net_init(void) {
    static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
    int error = 0;
    if (!InitOnceExecuteOnce(&once, tn_net_startup, &error, 0))
        return tn_net_fail(error ? error : (int)GetLastError());
    return 0;
}
/* Takes ownership of s, including on failure. Cleanup never replaces the original error. */
static tn_net* tn_net_wrap(tn_sock s, int64_t* result) {
    u_long one = 1;
    int error;
    tn_net* n = (tn_net*)calloc(1, sizeof *n);
    if (!n) { closesocket(s); *result = tn_net_fail(ENOMEM); return 0; }
    n->s = s; n->refs = 1; InitializeSRWLock(&n->io_lock); n->ev = WSACreateEvent();
    if (n->ev == WSA_INVALID_EVENT) { error = tn_net_err(); goto failed; }
    if (ioctlsocket(s, FIONBIO, &one) != 0) { error = tn_net_err(); goto failed; }
    if (!SetHandleInformation((HANDLE)s, HANDLE_FLAG_INHERIT, 0)) { error = (int)GetLastError(); goto failed; }
    return n;
failed:
    if (n->ev != WSA_INVALID_EVENT) WSACloseEvent(n->ev);
    closesocket(s); free(n); *result = tn_net_fail(error); return 0;
}
/* Returns the native error without changing tn_net_last, so discard paths preserve their primary failure. */
static int tn_net_dispose(tn_net* n) {
    int error = closesocket(n->s) != 0 ? tn_net_err() : 0;
    if (!WSACloseEvent(n->ev) && !error) error = tn_net_err();
    if (n->read_event && !WSACloseEvent(n->read_event) && !error) error = tn_net_err();
    if (n->write_event && !WSACloseEvent(n->write_event) && !error) error = tn_net_err();
    free(n); return error;
}
/* 0 ready, 1 the token, 2 the wait ended, 3 retry; negative NetError on failure. */
static int tn_net_block(tn_net* n, long mask, int64_t ms, int64_t th) {
    HANDLE h[3]; DWORD rc;
    if (ms > INT_MAX) ms = INT_MAX;
    if (n->split) {
        h[0] = n->ev; h[1] = (mask & FD_WRITE) ? n->write_event : n->read_event; h[2] = (HANDLE)(intptr_t)th;
        rc = WaitForMultipleObjects(th ? 3 : 2, h, FALSE, ms < 0 ? INFINITE : (DWORD)ms);
        if (rc == WAIT_OBJECT_0) {
            WSANETWORKEVENTS ne; int error = 0;
            AcquireSRWLockExclusive(&n->io_lock);
            if (WSAEnumNetworkEvents(n->s, n->ev, &ne) != 0) error = tn_net_err();
            else {
                if ((ne.lNetworkEvents & (FD_READ | FD_CLOSE)) && !WSASetEvent(n->read_event)) error = tn_net_err();
                if ((ne.lNetworkEvents & (FD_WRITE | FD_CLOSE)) && !WSASetEvent(n->write_event) && !error) error = tn_net_err();
            }
            ReleaseSRWLockExclusive(&n->io_lock);
            return error ? (int)tn_net_fail(error) : 0;
        }
        if (rc == WAIT_OBJECT_0 + 1) return 0;
        if (th && rc == WAIT_OBJECT_0 + 2) return 1;
        if (rc == WAIT_TIMEOUT) return 2;
        return (int)tn_net_fail((int)GetLastError());
    }
    h[0] = n->ev; h[1] = (HANDLE)(intptr_t)th;
    n->async_armed = 0;
    if (WSAEventSelect(n->s, n->ev, mask) != 0) return (int)tn_net_fail(tn_net_err());
    rc = WaitForMultipleObjects(th ? 2 : 1, h, FALSE, ms < 0 ? INFINITE : (DWORD)ms);
    if (rc == WAIT_OBJECT_0) {
        WSANETWORKEVENTS ne;
        if (WSAEnumNetworkEvents(n->s, n->ev, &ne) != 0) return (int)tn_net_fail(tn_net_err());
        if ((ne.lNetworkEvents & FD_CONNECT) && ne.iErrorCode[FD_CONNECT_BIT])
            return (int)tn_net_fail(ne.iErrorCode[FD_CONNECT_BIT]);
        return 0;
    }
    if (rc == WAIT_OBJECT_0 + 1) return 1;
    if (rc == WAIT_TIMEOUT) return 2;
    return (int)tn_net_fail((int)GetLastError());
}
#else
typedef int tn_sock;
#define TN_BAD (-1)
typedef struct tn_net { tn_sock s; int refs, split; uint16_t packet_info_port; } tn_net;
#define TN_WOULD EAGAIN
#define TN_INTR EINTR
static int tn_net_err(void) { return errno; }
static _Thread_local int tn_net_last;
#define TN_RD POLLIN
#define TN_WR POLLOUT
#define TN_AC POLLIN
#define TN_CN POLLOUT
static int tn_net_map(int e) {
    switch (e) {
    case ECONNREFUSED: return NE_REFUSED;
    case ECONNRESET: return NE_RESET;
    case ECONNABORTED: case EPIPE: return NE_ABORTED;
    case EADDRINUSE: return NE_INUSE;
    case EADDRNOTAVAIL: return NE_NOTAVAIL;
    case ENOTCONN: return NE_NOTCONN;
    case ETIMEDOUT: return NE_TIMEDOUT;
    case EHOSTUNREACH: case EHOSTDOWN: return NE_HOSTUNREACH;
    case ENETUNREACH: case ENETDOWN: return NE_NETUNREACH;
    case EACCES: case EPERM: return NE_DENIED;
    case EMSGSIZE: return NE_TOOBIG;
    case EAFNOSUPPORT: case EPROTONOSUPPORT: case EOPNOTSUPP: case ENOPROTOOPT: return NE_UNSUPPORTED;
    case EINVAL: return NE_INVALID;
    default: return NE_OTHER;
    }
}
static int64_t tn_net_init(void) { return 0; }
static tn_net* tn_net_wrap(tn_sock s, int64_t* result) {
    int flags, error;
    tn_net* n = (tn_net*)calloc(1, sizeof *n);
    if (!n) { close(s); *result = tn_net_fail(ENOMEM); return 0; }
    n->s = s; n->refs = 1;
    flags = fcntl(s, F_GETFL, 0);
    if (flags < 0 || fcntl(s, F_SETFL, flags | O_NONBLOCK) < 0 || fcntl(s, F_SETFD, FD_CLOEXEC) < 0) {
        error = errno; close(s); free(n); *result = tn_net_fail(error); return 0;
    }
    return n;
}
static int tn_net_dispose(tn_net* n) {
    // Linux may already release the fd on error; retrying could close an unrelated reused fd.
    int error = close(n->s) != 0 ? errno : 0;
    free(n); return error;
}
static int tn_net_block(tn_net* n, long mask, int64_t ms, int64_t th) {
    struct pollfd p[2]; int cnt = 1, rc;
    p[0].fd = n->s; p[0].events = (short)mask; p[0].revents = 0;
    if (th) { p[1].fd = (int)th; p[1].events = POLLIN; p[1].revents = 0; cnt = 2; }
    if (ms > INT_MAX) ms = INT_MAX;
    for (;;) {
        rc = poll(p, cnt, ms < 0 ? -1 : (int)ms);
        if (rc < 0) { if (errno == EINTR) return 3; return (int)tn_net_fail(errno); }
        if (rc == 0) return 2;
        if (cnt == 2 && p[1].revents) return 1;
        return 0;
    }
}
#endif

static int64_t tn_net_fail(int e) {
    int code = tn_net_map(e);
    tn_net_last = e;
    return -(int64_t)code;
}

static int tn_net_stopped(int64_t deadline_ns, int64_t token) {
    if (token && tn_cancel_is_set(token)) return NE_CANCELLED;
    if (deadline_ns >= 0 && tn_clock_monotonic_ns() >= deadline_ns) return NE_TIMEDOUT;
    return 0;
}

/* 0 ready, else NE_TIMEDOUT or NE_CANCELLED. A signaled token is waited on with the socket; a polled one is
   read in slices of 20 ms. */
static int tn_net_wait(tn_net* n, long mask, int64_t deadline_ns, int64_t token) {
    int64_t th = token ? tn_cancel_wait_handle(token) : 0;
    int polled = token && !th;
    for (;;) {
        int64_t ms = -1, now;
        int rc = tn_net_stopped(deadline_ns, token);
        if (rc) return rc;
        now = tn_clock_monotonic_ns();
        if (deadline_ns >= 0) {
            int64_t left = deadline_ns - now;
            ms = left <= 0 ? 0 : left / 1000000 + (left % 1000000 != 0);
        }
        if (polled && (ms < 0 || ms > 20)) ms = 20;
        rc = tn_net_block(n, mask, ms, th);
        if (rc < 0) return -rc;
        if (rc == 0) return 0;
        if (rc == 1) return NE_CANCELLED;
        if (deadline_ns >= 0 && tn_clock_monotonic_ns() >= deadline_ns) return NE_TIMEDOUT;
    }
}
static int64_t tn_net_deadline(int64_t timeout_ms) {
    int64_t now = tn_clock_monotonic_ns();
    if (timeout_ms < 0) return -1;
    if (timeout_ms > (INT64_MAX - now) / 1000000) return INT64_MAX;
    return now + timeout_ms * 1000000;
}

/* A split socket serializes only the short native attempts/event dispatch, never an OS wait. */
static int tn_net_receive(tn_net* n, uint8_t* buffer, int capacity, int* error) {
    int count;
#ifdef _WIN32
    if (n->split) AcquireSRWLockExclusive(&n->io_lock);
#endif
#ifdef __linux__
    count = (int)recv(n->s, buffer, (size_t)capacity, MSG_DONTWAIT);
#else
    count = (int)recv(n->s, (char*)buffer, capacity, 0);
#endif
    *error = count < 0 ? tn_net_err() : 0;
#ifdef _WIN32
    if (n->split) {
        if (*error == TN_WOULD && !WSAResetEvent(n->read_event)) *error = tn_net_err();
        ReleaseSRWLockExclusive(&n->io_lock);
    }
#endif
    return count;
}
// Owned, connected TCP sockets are nonblocking. Peek without consuming bytes.
int64_t tn_net_input_idle(int64_t handle) {
    tn_net *n = (tn_net *)(uintptr_t)handle;
    if (!n) return 0;
    char byte;
#ifdef _WIN32
    const int got = recv(n->s, &byte, 1, MSG_PEEK);
#else
    const int got = (int)recv(n->s, &byte, 1, MSG_PEEK | MSG_DONTWAIT);
#endif
    if (got >= 0) return 0; // Data or a peer write shutdown.
    const int error = tn_net_err();
#ifdef _WIN32
    return error == WSAEWOULDBLOCK;
#else
    return error == EAGAIN || error == EWOULDBLOCK;
#endif
}

static int tn_net_send(tn_net* n, const uint8_t* buffer, int length, int* error) {
    int count;
#ifdef _WIN32
    if (n->split) AcquireSRWLockExclusive(&n->io_lock);
    count = send(n->s, (const char*)buffer, length, 0);
#else
    count = (int)send(n->s, buffer, (size_t)length, MSG_NOSIGNAL | MSG_DONTWAIT);
#endif
    *error = count < 0 ? tn_net_err() : 0;
#ifdef _WIN32
    if (n->split) {
        if (*error == TN_WOULD && !WSAResetEvent(n->write_event)) *error = tn_net_err();
        ReleaseSRWLockExclusive(&n->io_lock);
    }
#endif
    return count;
}

static tn_sock tn_net_socket_protocol(int family, int type, int protocol) {
#ifdef _WIN32
    return WSASocketW(family, type, protocol, 0, 0, WSA_FLAG_NO_HANDLE_INHERIT | WSA_FLAG_OVERLAPPED);
#elif defined(__linux__)
    return socket(family, type | SOCK_CLOEXEC, protocol);
#else
    return socket(family, type, protocol);
#endif
}

static tn_sock tn_net_socket(int family, int type) {
    return tn_net_socket_protocol(family, type, 0);
}

#ifdef _WIN32
/* The request and its buffers must live until Winsock acknowledges cancellation. */
static void tn_net_cancel_overlapped(tn_sock s, WSAOVERLAPPED* ov) {
    DWORD bytes = 0, flags = 0;
    CancelIoEx((HANDLE)s, ov);
    WSAGetOverlappedResult(s, ov, &bytes, TRUE, &flags);
}

static int64_t tn_net_wait_overlapped(tn_sock s, WSAOVERLAPPED* ov, DWORD* bytes, int64_t dl, int64_t token) {
    int64_t th = token ? tn_cancel_wait_handle(token) : 0;
    HANDLE handles[2] = {ov->hEvent, (HANDLE)(intptr_t)th};
    int64_t result;
    for (;;) {
        int stopped = tn_net_stopped(dl, token);
        if (stopped) { result = -stopped; break; }
        int64_t ms = -1;
        if (dl >= 0) {
            int64_t left = dl - tn_clock_monotonic_ns();
            ms = left <= 0 ? 0 : left / 1000000 + (left % 1000000 != 0);
        }
        if (token && !th && (ms < 0 || ms > 20)) ms = 20;
        if (ms > INT_MAX) ms = INT_MAX;
        DWORD rc = WaitForMultipleObjects(th ? 2 : 1, handles, FALSE, ms < 0 ? INFINITE : (DWORD)ms);
        if (rc == WAIT_OBJECT_0) {
            DWORD flags = 0;
            if (WSAGetOverlappedResult(s, ov, bytes, FALSE, &flags)) return 0;
            int error = tn_net_err();
            result = tn_net_fail(error);
            if (error != WSA_IO_INCOMPLETE) return result;
            break;
        }
        if (rc == WAIT_OBJECT_0 + 1) { result = -NE_CANCELLED; break; }
        if (rc != WAIT_TIMEOUT) { result = tn_net_fail((int)GetLastError()); break; }
    }
    tn_net_cancel_overlapped(s, ov);
    return result;
}

#ifdef TN_NET_FAST_OPEN_WINDOWS
static int tn_net_fast_open_windows_begin(tn_net* n, const struct sockaddr_storage* remote, int remote_len,
                                          const uint8_t* data, DWORD length, WSAOVERLAPPED* ov, DWORD* bytes) {
    DWORD enabled = 1;
    if (setsockopt(n->s, IPPROTO_TCP, TCP_FASTOPEN, (const char*)&enabled, sizeof enabled) != 0)
        return tn_net_err();
    struct sockaddr_storage local = {0};
    local.ss_family = remote->ss_family;
    if (bind(n->s, (const struct sockaddr*)&local, remote_len) != 0) return tn_net_err();
    GUID id = WSAID_CONNECTEX;
    LPFN_CONNECTEX connect_ex;
    if (WSAIoctl(n->s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof id, &connect_ex, sizeof connect_ex,
                 bytes, NULL, NULL) != 0) return tn_net_err();
    ov->hEvent = n->ev;
    *bytes = 0;
    return connect_ex(n->s, (const struct sockaddr*)remote, remote_len, (void*)data, length, bytes, ov)
        ? 0 : tn_net_err();
}

static int tn_net_fast_open_windows_finish(tn_net* n) {
    if (setsockopt(n->s, SOL_SOCKET, SO_UPDATE_CONNECT_CONTEXT, NULL, 0) != 0) return tn_net_err();
    if (!WSAResetEvent(n->ev)) return tn_net_err();
    int one = 1;
    if (setsockopt(n->s, IPPROTO_TCP, TCP_NODELAY, (const char*)&one, sizeof one) != 0) return tn_net_err();
    return 0;
}

static int64_t tn_net_connect_fast_open_windows(tn_net* n, const struct sockaddr_storage* remote, int remote_len,
                                                const uint8_t* data, DWORD length, int64_t dl, int64_t token,
                                                int64_t* accepted) {
    WSAOVERLAPPED ov = {0};
    DWORD bytes = 0;
    int error = tn_net_fast_open_windows_begin(n, remote, remote_len, data, length, &ov, &bytes);
    if (error == WSA_IO_PENDING) {
        int64_t result = tn_net_wait_overlapped(n->s, &ov, &bytes, dl, token);
        if (result < 0) return result;
    } else if (error) return tn_net_fail(error);
    error = tn_net_fast_open_windows_finish(n);
    if (error) return tn_net_fail(error);
    *accepted = bytes;
    return (int64_t)(intptr_t)n;
}
#endif

/* The accepted socket exists non-inheritable before the provider can publish a connection.
   Owns the request, event and address buffer until completion, including cancellation. */
static int64_t tn_net_accept_windows(tn_net* listener, int64_t dl, int64_t token) {
    GUID id = WSAID_ACCEPTEX; LPFN_ACCEPTEX accept_ex;
    struct sockaddr_storage address; int len = sizeof address;
    char addresses[2 * (sizeof(struct sockaddr_storage) + 16)];
    DWORD bytes = 0; WSAOVERLAPPED ov;
    tn_net* n; tn_sock s; int64_t result = 0;
    int error, stopped = tn_net_stopped(dl, token);
    if (stopped) return -stopped;
    if (getsockname(listener->s, (struct sockaddr*)&address, &len) != 0)
        return tn_net_fail(tn_net_err());
    if (WSAIoctl(listener->s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof id,
                 &accept_ex, sizeof accept_ex, &bytes, 0, 0) != 0)
        return tn_net_fail(tn_net_err());
    s = tn_net_socket(address.ss_family, SOCK_STREAM);
    if (s == TN_BAD) return tn_net_fail(tn_net_err());
    n = tn_net_wrap(s, &result);
    if (!n) return result;
    memset(&ov, 0, sizeof ov); ov.hEvent = n->ev;
    for (;;) {
        stopped = tn_net_stopped(dl, token);
        if (stopped) { result = -stopped; goto done; }
        if (accept_ex(listener->s, s, addresses, 0, sizeof addresses / 2, sizeof addresses / 2, &bytes, &ov)) break;
        error = tn_net_err();
        if (error == TN_INTR) continue; // No request was submitted; pending requests are settled below.
        if (error != ERROR_IO_PENDING) { result = tn_net_fail(error); goto done; }
        result = tn_net_wait_overlapped(listener->s, &ov, &bytes, dl, token);
        if (result < 0) goto done;
        break;
    }
    if (setsockopt(s, SOL_SOCKET, SO_UPDATE_ACCEPT_CONTEXT, (const char*)&listener->s, sizeof listener->s) != 0) {
        result = tn_net_fail(tn_net_err()); goto done;
    }
    { int one = 1;
      if (setsockopt(s, IPPROTO_TCP, TCP_NODELAY, (const char*)&one, sizeof one) != 0) {
          result = tn_net_fail(tn_net_err()); goto done;
      } }
    return (int64_t)(intptr_t)n;
done:
    tn_net_dispose(n); return result;
}
#endif

/* family 4 or 6, 16 address bytes (IPv4 in the first four), a port and an IPv6 scope */
static int tn_net_sockaddr(const uint8_t* a, int64_t family, int64_t port, int64_t scope, struct sockaddr_storage* ss, int* len) {
    memset(ss, 0, sizeof *ss);
    if (family == 4) {
        struct sockaddr_in* v = (struct sockaddr_in*)ss;
        v->sin_family = AF_INET; memcpy(&v->sin_addr, a, 4); v->sin_port = htons((uint16_t)port);
        *len = (int)sizeof *v; return 1;
    }
    if (family == 6) {
        struct sockaddr_in6* v = (struct sockaddr_in6*)ss;
        v->sin6_family = AF_INET6; memcpy(&v->sin6_addr, a, 16); v->sin6_port = htons((uint16_t)port);
        v->sin6_scope_id = (uint32_t)scope;
        *len = (int)sizeof *v; return 1;
    }
    return 0;
}

/* A positive Fast Open send has started the handshake, not completed it.
   With no cookie, EINPROGRESS means no initial bytes were accepted. */
#ifdef TN_NET_FAST_OPEN_LINUX
static int tn_net_fast_open_begin(tn_sock socket, struct sockaddr_storage* addr, int address_len,
                                  const uint8_t* data, size_t length, int* accepted) {
    ssize_t sent = sendto(socket, data, length, MSG_FASTOPEN | MSG_NOSIGNAL,
                          (struct sockaddr*)addr, address_len);
    if (sent >= 0) {
        *accepted = (int)sent;
        errno = EINPROGRESS;
        return -1;
    }
    if (errno == EOPNOTSUPP || errno == ENOPROTOOPT) {
        /* Disabled by the kernel before starting a connection. */
        return connect(socket, (struct sockaddr*)addr, address_len);
    }
    return -1;
}
#endif

/* One blocking call, run inside the collector's blocking region. */
enum { OP_LISTEN, OP_CONNECT, OP_ACCEPT, OP_READ, OP_WRITE };
typedef struct {
    int op; const uint8_t* addr; int64_t family, port, scope, backlog, timeout_ms, token, cap;
    tn_net* net; uint8_t* in; const uint8_t* out; int64_t* fast_accepted; int64_t result;
} tn_net_call;

static void tn_net_run(void* p) {
    tn_net_call* c = (tn_net_call*)p;
    struct sockaddr_storage ss; int len = 0;
    int64_t dl = tn_net_deadline(c->timeout_ms);
    c->result = tn_net_init();
    if (c->result < 0) return;
    switch (c->op) {
    case OP_LISTEN: {
        tn_sock s; int one = 1, zero = 0; tn_net* n;
        if (!tn_net_sockaddr(c->addr, c->family, c->port, c->scope, &ss, &len)) { c->result = -NE_INVALID; return; }
        s = tn_net_socket(c->family == 4 ? AF_INET : AF_INET6, SOCK_STREAM);
        if (s == TN_BAD) { c->result = tn_net_fail(tn_net_err()); return; }
#ifdef _WIN32
        int configured = setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (const char*)&one, sizeof one);
#else
        int configured = setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
#endif
        if (configured == 0 && c->family == 6) configured = setsockopt(s, IPPROTO_IPV6, IPV6_V6ONLY, (const char*)&zero, sizeof zero);
        if (configured != 0 || bind(s, (struct sockaddr*)&ss, len) != 0 || listen(s, (int)c->backlog) != 0) {
            int e = tn_net_err();
#ifdef _WIN32
            closesocket(s);
#else
            close(s);
#endif
            c->result = tn_net_fail(e); return;
        }
        n = tn_net_wrap(s, &c->result);
        if (n) c->result = (int64_t)(intptr_t)n;
        return;
    }
    case OP_CONNECT: {
        tn_sock s; tn_net* n; int one = 1;
        int stopped;
#ifdef _WIN32
retry_connect:
#endif
        stopped = tn_net_stopped(dl, c->token);
        if (stopped) { c->result = -stopped; return; }
        if (!tn_net_sockaddr(c->addr, c->family, c->port, c->scope, &ss, &len)) { c->result = -NE_INVALID; return; }
#if !defined(TN_NET_FAST_OPEN_LINUX) && !defined(TN_NET_FAST_OPEN_WINDOWS)
        if (c->fast_accepted) { c->result = -NE_UNSUPPORTED; return; }
#endif
        s = tn_net_socket(c->family == 4 ? AF_INET : AF_INET6, SOCK_STREAM);
        if (s == TN_BAD) { c->result = tn_net_fail(tn_net_err()); return; }
        n = tn_net_wrap(s, &c->result);
        if (!n) return;
        int connected, accepted = 0;
#ifdef TN_NET_FAST_OPEN_WINDOWS
        if (c->fast_accepted) {
            DWORD length = c->cap > TN_NET_SEND_CAP ? TN_NET_SEND_CAP : (DWORD)c->cap;
            c->result = tn_net_connect_fast_open_windows(n, &ss, len, c->out, length, dl, c->token, c->fast_accepted);
            if (c->result < 0) tn_net_dispose(n);
            return;
        }
#elif defined(TN_NET_FAST_OPEN_LINUX)
        if (c->fast_accepted) {
            size_t count = c->cap > TN_NET_SEND_CAP ? TN_NET_SEND_CAP : (size_t)c->cap;
            connected = tn_net_fast_open_begin(s, &ss, len, c->out, count, &accepted);
        } else
#endif
        connected = connect(s, (struct sockaddr*)&ss, len);
        if (connected != 0) {
            int e = tn_net_err(), w;
#ifdef _WIN32
            // Legacy Winsock interruption cancels the attempt; retry on fresh state, under the same dl.
            if (e == TN_INTR) { tn_net_dispose(n); goto retry_connect; }
            int pending = e == WSAEWOULDBLOCK;
#else
            // POSIX EINTR leaves the original request running, just like EINPROGRESS.
            int pending = e == EINPROGRESS || e == TN_INTR;
#endif
            if (!pending) { c->result = tn_net_fail(e); tn_net_dispose(n); return; }
            w = tn_net_wait(n, TN_CN, dl, c->token);
            if (w) { c->result = -w; tn_net_dispose(n); return; }
#ifndef _WIN32
            { int soe = 0; socklen_t l = sizeof soe;
              if (getsockopt(s, SOL_SOCKET, SO_ERROR, &soe, &l) != 0) { c->result = tn_net_fail(errno); tn_net_dispose(n); return; }
              if (soe) { c->result = tn_net_fail(soe); tn_net_dispose(n); return; } }
#endif
        }
        if (setsockopt(s, IPPROTO_TCP, TCP_NODELAY, (const char*)&one, sizeof one) != 0) {
            c->result = tn_net_fail(tn_net_err()); tn_net_dispose(n); return;
        }
        if (c->fast_accepted) *c->fast_accepted = accepted;
        c->result = (int64_t)(intptr_t)n;
        return;
    }
    case OP_ACCEPT: {
#ifdef _WIN32
        c->result = tn_net_accept_windows(c->net, dl, c->token); return;
#else
        for (;;) {
            int w = tn_net_stopped(dl, c->token); tn_sock s;
            if (w) { c->result = -w; return; }
#if defined(__linux__)
            s = accept4(c->net->s, 0, 0, SOCK_CLOEXEC);
#else
            s = accept(c->net->s, 0, 0);
#endif
            if (s != TN_BAD) {
                tn_net* n = tn_net_wrap(s, &c->result); int one = 1;
                if (!n) return;
                if (setsockopt(s, IPPROTO_TCP, TCP_NODELAY, (const char*)&one, sizeof one) != 0) {
                    c->result = tn_net_fail(tn_net_err()); tn_net_dispose(n); return;
                }
                c->result = (int64_t)(intptr_t)n; return;
            }
            int error = tn_net_err();
            if (error == TN_INTR) continue;
            if (error != TN_WOULD) { c->result = tn_net_fail(error); return; }
            w = tn_net_wait(c->net, TN_AC, dl, c->token);
            if (w) { c->result = -w; return; }
        }
#endif
    }
    case OP_READ: {
        for (;;) {
            int w = tn_net_stopped(dl, c->token), r, error;
            if (w) { c->result = -w; return; }
            r = tn_net_receive(c->net, c->in, c->cap > INT_MAX ? INT_MAX : (int)c->cap, &error);
            if (r >= 0) { c->result = r; return; }
            if (error == TN_INTR) continue;
            if (error != TN_WOULD) { c->result = tn_net_fail(error); return; }
            w = tn_net_wait(c->net, TN_RD, dl, c->token);
            if (w) { c->result = -w; return; }
        }
    }
    case OP_WRITE: {
        int64_t done = 0;
        while (done < c->cap) {
            int w = tn_net_stopped(dl, c->token), error;
            int64_t left = c->cap - done, chunk = left < TN_NET_SEND_CAP ? left : TN_NET_SEND_CAP;
            if (w) { c->result = done ? done : -w; return; }
            int r = tn_net_send(c->net, c->out + done, (int)chunk, &error);
            if (r == 0) { c->result = done; return; }
            if (r > 0) { done += r; continue; }
            if (error == TN_INTR) continue;
            if (error != TN_WOULD) { c->result = done ? done : tn_net_fail(error); return; }
            w = tn_net_wait(c->net, TN_WR, dl, c->token);
            if (w) { c->result = done ? done : -w; return; }
        }
        c->result = done;
        return;
    }
    }
}
static int64_t tn_net_do(tn_net_call* c) {
    c->result = -NE_OTHER;
    tn_gc_blocking_call(tn_net_run, c);
    return c->result;
}

int64_t tn_net_last_code(void) { return tn_net_last; }

int64_t tn_net_listen(const uint8_t* addr, int64_t family, int64_t port, int64_t scope, int64_t backlog) {
    tn_net_call c; memset(&c, 0, sizeof c);
    c.op = OP_LISTEN; c.addr = addr; c.family = family; c.port = port; c.scope = scope; c.backlog = backlog; c.timeout_ms = -1;
    return tn_net_do(&c);
}
int64_t tn_net_connect(const uint8_t* addr, int64_t family, int64_t port, int64_t scope, int64_t timeout_ms, int64_t token) {
    tn_net_call c; memset(&c, 0, sizeof c);
    c.op = OP_CONNECT; c.addr = addr; c.family = family; c.port = port; c.scope = scope; c.timeout_ms = timeout_ms; c.token = token;
    return tn_net_do(&c);
}
int64_t tn_net_connect_fast_open(const uint8_t* addr, int64_t family, int64_t port, int64_t scope,
                                const uint8_t* data, int64_t length, int64_t timeout_ms, int64_t token, int64_t* accepted) {
    if (!addr || !data || length <= 0 || !accepted) return -NE_INVALID;
    tn_net_call c = {0};
    c.op = OP_CONNECT; c.addr = addr; c.family = family; c.port = port; c.scope = scope;
    c.out = data; c.cap = length; c.fast_accepted = accepted; c.timeout_ms = timeout_ms; c.token = token;
    return tn_net_do(&c);
}
int64_t tn_net_accept(int64_t listener, int64_t timeout_ms, int64_t token) {
    tn_net_call c; memset(&c, 0, sizeof c);
    c.op = OP_ACCEPT; c.net = (tn_net*)(intptr_t)listener; c.timeout_ms = timeout_ms; c.token = token;
    return tn_net_do(&c);
}
int64_t tn_net_read(int64_t h, uint8_t* buf, int64_t cap, int64_t timeout_ms, int64_t token) {
    tn_net_call c; memset(&c, 0, sizeof c);
    c.op = OP_READ; c.net = (tn_net*)(intptr_t)h; c.in = buf; c.cap = cap; c.timeout_ms = timeout_ms; c.token = token;
    return tn_net_do(&c);
}
int64_t tn_net_write(int64_t h, const uint8_t* buf, int64_t len, int64_t timeout_ms, int64_t token) {
    tn_net_call c; memset(&c, 0, sizeof c);
    c.op = OP_WRITE; c.net = (tn_net*)(intptr_t)h; c.out = buf; c.cap = len; c.timeout_ms = timeout_ms; c.token = token;
    return tn_net_do(&c);
}
int64_t tn_net_shutdown_write(int64_t h) {
    tn_net* n = (tn_net*)(intptr_t)h;
#ifdef _WIN32
    if (shutdown(n->s, SD_SEND) != 0) { int e = tn_net_err(); return e == WSAENOTCONN ? 0 : tn_net_fail(e); }
#else
    if (shutdown(n->s, SHUT_WR) != 0) { int e = tn_net_err(); return e == ENOTCONN ? 0 : tn_net_fail(e); }
#endif
    return 0;
}
/* which: 0 local, 1 peer. out: 24 bytes = 16 address, 2 port (little endian), 2 zero, 4 scope (little endian).
   Returns the family (4 or 6) or an error. */
int64_t tn_net_addr(int64_t h, int64_t which, uint8_t* out) {
    tn_net* n = (tn_net*)(intptr_t)h;
    struct sockaddr_storage ss;
#ifdef _WIN32
    int len = (int)sizeof ss;
#else
    socklen_t len = (socklen_t)sizeof ss;
#endif
    int rc = which == 0 ? getsockname(n->s, (struct sockaddr*)&ss, &len) : getpeername(n->s, (struct sockaddr*)&ss, &len);
    uint16_t port; uint32_t scope = 0; int64_t family;
    if (rc != 0) return tn_net_fail(tn_net_err());
    memset(out, 0, 24);
    if (ss.ss_family == AF_INET) {
        struct sockaddr_in* v = (struct sockaddr_in*)&ss;
        memcpy(out, &v->sin_addr, 4); port = ntohs(v->sin_port); family = 4;
    } else {
        struct sockaddr_in6* v = (struct sockaddr_in6*)&ss;
        memcpy(out, &v->sin6_addr, 16); port = ntohs(v->sin6_port); scope = v->sin6_scope_id; family = 6;
    }
    out[16] = (uint8_t)(port & 0xff); out[17] = (uint8_t)(port >> 8);
    out[20] = (uint8_t)(scope & 0xff); out[21] = (uint8_t)((scope >> 8) & 0xff);
    out[22] = (uint8_t)((scope >> 16) & 0xff); out[23] = (uint8_t)((scope >> 24) & 0xff);
    return family;
}
int64_t tn_net_close(int64_t h) {
    tn_net* n = (tn_net*)(intptr_t)h;
    if (n && __atomic_fetch_sub(&n->refs, 1, __ATOMIC_ACQ_REL) == 1) {
        int error = tn_net_dispose(n); if (error) return tn_net_fail(error);
    }
    return 0;
}

/* The managed H2 pool takes a reference after the completed handshake.
 * Only the serialized pump subsequently uses this nonblocking socket. */
int64_t tn_net_h2_retain(int64_t handle) {
    tn_net *n=(tn_net *)(intptr_t)handle;
    if (!n || n->split) return -1;
    __atomic_fetch_add(&n->refs,1,__ATOMIC_RELAXED);
    return 0;
}
int64_t tn_net_h2_io(int64_t handle, uint8_t *p, int size, int writing) {
    tn_net *n=(tn_net *)(intptr_t)handle;
    int error=0;
    int count=writing ? tn_net_send(n,p,size,&error) : tn_net_receive(n,p,size,&error);
    if (count<0 && (error==TN_WOULD || error==TN_INTR)) return 0;
    return count>0 ? count : -1;
}

#ifndef _WIN32
#include <pthread.h>
#endif

/* One sync H2 driver owns socket I/O. Worker completions share a latched
   wakeup, so a notification between checking the session and waiting sticks. */
typedef struct {
    tn_net *net;
    int64_t cancel, deadline;
    int writing, result;
#ifdef _WIN32
    HANDLE wake;
#else
    int fd[2];
#endif
} tn_h2_watch;

void *tn_net_h2_watch_new(int64_t socket, int64_t cancel) {
    tn_net *n=(tn_net *)(intptr_t)socket;
    tn_h2_watch *w=calloc(1,sizeof *w);
    if (!w) return NULL;
    w->net=n;
    w->cancel=cancel;
#ifdef _WIN32
    w->wake=CreateEventW(NULL,FALSE,FALSE,NULL);
    if (!w->wake) { free(w); return NULL; }
    n->async_armed=0;
    if (WSAEventSelect(n->s,n->ev,FD_READ|FD_WRITE|FD_CLOSE)) {
        CloseHandle(w->wake); free(w); return NULL;
    }
#else
    if (pipe(w->fd)) { free(w); return NULL; }
    for (int i=0;i<2;++i) {
        if (fcntl(w->fd[i],F_SETFD,FD_CLOEXEC)<0 ||
            fcntl(w->fd[i],F_SETFL,O_NONBLOCK)<0) {
            close(w->fd[0]); close(w->fd[1]); free(w); return NULL;
        }
    }
#endif
    return w;
}

/* Shared by pool and session locks. Only short native work runs under
 * these locks, never a blocking socket wait or a managed callback. */
void *tn_net_h2_mutex_new(void) {
#ifdef _WIN32
    SRWLOCK *lock=malloc(sizeof *lock);
    if (lock) InitializeSRWLock(lock);
#else
    pthread_mutex_t *lock=malloc(sizeof *lock);
    if (lock && pthread_mutex_init(lock,NULL)) { free(lock); return NULL; }
#endif
    return lock;
}

void tn_net_h2_mutex_free(void *lock) {
#ifndef _WIN32
    pthread_mutex_destroy(lock);
#endif
    free(lock);
}

void tn_net_h2_lock(void *lock) {
#ifdef _WIN32
    AcquireSRWLockExclusive(lock);
#else
    pthread_mutex_lock(lock);
#endif
}

void tn_net_h2_unlock(void *lock) {
#ifdef _WIN32
    ReleaseSRWLockExclusive(lock);
#else
    pthread_mutex_unlock(lock);
#endif
}

void tn_net_h2_watch_free(void *handle) {
    tn_h2_watch *w=handle;
#ifdef _WIN32
    WSAEventSelect(w->net->s,NULL,0);
    CloseHandle(w->wake);
#else
    close(w->fd[0]); close(w->fd[1]);
#endif
    free(w);
}

void tn_net_h2_notify(void *handle) {
    tn_h2_watch *w=handle;
#ifdef _WIN32
    SetEvent(w->wake);
#else
    /* A full pipe already guarantees readiness. */
    while (write(w->fd[1],"x",1)<0 && errno==EINTR) {}
#endif
}

static void tn_h2_wait_native(void *arg) {
    tn_h2_watch *w=arg;
    w->result=0;
    for (;;) {
        int ms=-1;
        if (w->deadline!=INT64_MAX) {
            int64_t now=tn_clock_monotonic_ns();
            if (now>=w->deadline) return;
            int64_t left=w->deadline-now;
            int64_t rounded=left/1000000+(left%1000000!=0);
            ms=rounded>INT_MAX ? INT_MAX : (int)rounded;
        }
#ifdef _WIN32
        HANDLE events[]={w->wake,w->net->ev,(HANDLE)(intptr_t)w->cancel};
        DWORD rc=WaitForMultipleObjects(w->cancel?3:2,events,FALSE,ms<0?INFINITE:(DWORD)ms);
        if (rc==WAIT_TIMEOUT) continue;
        if (rc==WAIT_OBJECT_0+1) {
            WSANETWORKEVENTS ne;
            if (WSAEnumNetworkEvents(w->net->s,w->net->ev,&ne)) w->result=-1;
        } else if (rc==WAIT_FAILED) w->result=-1;
#else
        struct pollfd fds[]={{w->net->s,w->writing?POLLOUT:POLLIN,0},
                             {w->fd[0],POLLIN,0},{(int)w->cancel,POLLIN,0}};
        int rc=poll(fds,w->cancel?3:2,ms);
        if (!rc || (rc<0 && errno==EINTR)) continue;
        if (rc<0 || (fds[0].revents&POLLNVAL)) w->result=-1;
        else if (fds[1].revents&POLLIN) {
            char buf[256];
            while (read(w->fd[0],buf,sizeof buf)<0 && errno==EINTR) {}
        }
#endif
        return;
    }
}

int tn_net_h2_wait(void *handle, int writing, int64_t deadline) {
    tn_h2_watch *w=handle;
    w->writing=writing;
    w->deadline=deadline;
    tn_gc_blocking_call(tn_h2_wait_native,w);
    return w->result;
}

/* Shared HTTP/2 socket notifications. On Windows the manual-reset event
 * is acknowledged only by the serialized pump, before it retries I/O. */
int tn_net_h2_arm(int64_t handle, uintptr_t *waitable) {
    tn_net *n=(tn_net *)(intptr_t)handle;
#ifdef _WIN32
    if (WSAEventSelect(n->s,n->ev,FD_READ|FD_WRITE|FD_CLOSE)) return -1;
    n->async_armed=0;
    *waitable=(uintptr_t)n->ev;
#else
    *waitable=(uintptr_t)n->s;
#endif
    return 0;
}
int tn_net_h2_ack(int64_t handle) {
#ifdef _WIN32
    tn_net *n=(tn_net *)(intptr_t)handle;
    WSANETWORKEVENTS ne;
    return WSAEnumNetworkEvents(n->s,n->ev,&ne);
#else
    (void)handle;
    return 0;
#endif
}
