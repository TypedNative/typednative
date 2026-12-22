/* Included after net.c. The common stream I/O and readiness paths are family-neutral. */
#include <stddef.h>
#ifdef _WIN32
#include <afunix.h>
#else
#include <sys/un.h>
#endif

typedef struct tn_unix_call {
    struct sockaddr_un address;
    int address_len, backlog;
    tn_net* listener;
    int64_t deadline, token, result;
} tn_unix_call;

static int tn_unix_path(tn_unix_call* call, const uint8_t* path, int64_t length) {
    if (!path || length < 1 || length > 107 || length >= (int64_t)sizeof call->address.sun_path ||
        memchr(path, 0, (size_t)length)) return 0;
#ifdef _WIN32
    int letter = path[0] | 32;
    if (length < 4 || letter < 'a' || letter > 'z' || path[1] != ':' ||
        (path[2] != '\\' && path[2] != '/') ||
        !MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, (const char*)path, (int)length, NULL, 0)) return 0;
#else
    if (path[0] != '/') return 0;
#endif
    call->address.sun_family = AF_UNIX;
    memcpy(call->address.sun_path, path, (size_t)length);
    call->address_len = (int)(offsetof(struct sockaddr_un, sun_path) + (size_t)length + 1);
    return 1;
}

/* Windows AF_UNIX uses the basic accept operation. The listener was created
   non-inheritable and wrapping the accepted socket enforces that flag as well. */
static tn_sock tn_unix_accept_socket(tn_net* listener) {
#if defined(__linux__)
    return accept4(listener->s, NULL, NULL, SOCK_CLOEXEC | SOCK_NONBLOCK);
#else
    return accept(listener->s, NULL, NULL);
#endif
}

static void tn_unix_accept_run(void* arg) {
    tn_unix_call* call = arg;
    for (;;) {
        int stopped = tn_net_stopped(call->deadline, call->token);
        if (stopped) { call->result = -stopped; return; }
        tn_sock socket = tn_unix_accept_socket(call->listener);
        if (socket != TN_BAD) {
            tn_net* net = tn_net_wrap(socket, &call->result);
            if (net) call->result = (int64_t)(intptr_t)net;
            return;
        }
        int error = tn_net_err();
        if (error == TN_INTR) continue;
        if (error != TN_WOULD) { call->result = tn_net_fail(error); return; }
        stopped = tn_net_wait(call->listener, TN_AC, call->deadline, call->token);
        if (stopped) { call->result = -stopped; return; }
    }
}

static void tn_unix_open_run(void* arg) {
    tn_unix_call* call = arg;
    int stopped = tn_net_stopped(call->deadline, call->token);
    if (stopped) { call->result = -stopped; return; }
    call->result = tn_net_init();
    if (call->result < 0) return;
    tn_sock socket = tn_net_socket(AF_UNIX, SOCK_STREAM);
    if (socket == TN_BAD) { call->result = tn_net_fail(tn_net_err()); return; }
    tn_net* net = tn_net_wrap(socket, &call->result);
    if (!net) return;
    struct sockaddr* addr = (struct sockaddr*)&call->address;
    if (call->backlog > 0) {
        if (bind(socket, addr, call->address_len) != 0 || listen(socket, call->backlog) != 0) {
            call->result = tn_net_fail(tn_net_err());
            goto failed;
        }
    } else if (connect(socket, addr, call->address_len) != 0) {
        int error = tn_net_err();
#ifdef _WIN32
        int pending = error == WSAEWOULDBLOCK;
#else
        int pending = error == EINPROGRESS || error == EINTR;
#endif
        if (!pending) { call->result = tn_net_fail(error); goto failed; }
        stopped = tn_net_wait(net, TN_CN, call->deadline, call->token);
        if (stopped) { call->result = -stopped; goto failed; }
#ifndef _WIN32
        socklen_t len = sizeof error;
        if (getsockopt(socket, SOL_SOCKET, SO_ERROR, &error, &len) != 0) error = errno;
        if (error) { call->result = tn_net_fail(error); goto failed; }
#endif
    }
    call->result = (int64_t)(intptr_t)net;
    return;
failed:
    tn_net_dispose(net);
}

int64_t tn_net_unix_open(const uint8_t* path, int64_t length, int64_t backlog,
                         int64_t deadline, int64_t token) {
    tn_unix_call call = {0};
    if (backlog < 0 || backlog > INT_MAX || !tn_unix_path(&call, path, length)) return -NE_INVALID;
    call.backlog = (int)backlog;
    call.deadline = deadline == INT64_MAX ? -1 : deadline;
    call.token = token;
    tn_gc_blocking_call(tn_unix_open_run, &call);
    return call.result;
}

int64_t tn_net_unix_accept(int64_t handle, int64_t deadline, int64_t token) {
    if (!handle) return -NE_STATE;
    tn_unix_call call = {0};
    call.listener = (tn_net*)(intptr_t)handle;
    call.deadline = deadline == INT64_MAX ? -1 : deadline;
    call.token = token;
    tn_gc_blocking_call(tn_unix_accept_run, &call);
    return call.result;
}
