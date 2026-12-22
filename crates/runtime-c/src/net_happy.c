/* Included after net.c. Candidate bytes are copied before the blocking bracket. */
#define TN_HAPPY_MAX 32
#define TN_HAPPY_DELAY_NS INT64_C(250000000)

typedef struct tn_happy_call {
    uint8_t records[TN_HAPPY_MAX][24];
    int count, order[TN_HAPPY_MAX], next, live, winner, last_code;
    tn_net* pending[TN_HAPPY_MAX];
    int64_t deadline, token, result, next_start, last_failure;
} tn_happy_call;

/* Zero means pending, one means connected, negative means that no socket remains. */
static int64_t tn_happy_start(const uint8_t* record, tn_net** socket_out) {
    struct sockaddr_storage endpoint;
    int len;
    int port = record[16] | (record[17] << 8);
    uint32_t scope = record[20] | ((uint32_t)record[21] << 8) |
                     ((uint32_t)record[22] << 16) | ((uint32_t)record[23] << 24);
    if (!port || !tn_net_sockaddr(record, record[18], port, scope, &endpoint, &len))
        return -NE_INVALID;
    tn_sock socket = tn_net_socket(endpoint.ss_family, SOCK_STREAM);
    if (socket == TN_BAD) return tn_net_fail(tn_net_err());
    int64_t failure;
    tn_net* net = tn_net_wrap(socket, &failure);
    if (!net) return failure;
#ifdef _WIN32
    if (WSAEventSelect(socket, net->ev, FD_CONNECT) != 0) {
        failure = tn_net_fail(tn_net_err());
        tn_net_dispose(net);
        return failure;
    }
#endif
    int result = connect(socket, (struct sockaddr*)&endpoint, len);
    if (result != 0) {
        int error = tn_net_err();
#ifdef _WIN32
        int pending = error == WSAEWOULDBLOCK;
#else
        int pending = error == EINPROGRESS || error == EINTR;
#endif
        if (!pending) {
            failure = tn_net_fail(error);
            tn_net_dispose(net);
            return failure;
        }
    }
    *socket_out = net;
    return result == 0;
}

/* Return an index plus one, zero at the next wake time, or a negative error. */
static int tn_happy_wait(tn_net** pending, int count, int64_t until, int64_t token_handle, int polled_token) {
    int indices[TN_HAPPY_MAX], size = 0;
#ifdef _WIN32
    HANDLE handles[TN_HAPPY_MAX + 1];
#else
    struct pollfd handles[TN_HAPPY_MAX + 1];
#endif
    for (int i = 0; i < count; ++i) {
        if (!pending[i]) continue;
        indices[size] = i;
#ifdef _WIN32
        handles[size++] = pending[i]->ev;
#else
        handles[size++] = (struct pollfd){ pending[i]->s, POLLOUT, 0 };
#endif
    }
    int64_t now = tn_clock_monotonic_ns();
    int64_t left = until < 0 || until <= now ? 0 : until - now;
    int64_t ms = until < 0 ? -1 : left / 1000000 + (left % 1000000 != 0);
    if (ms > INT_MAX) ms = INT_MAX;
    if (polled_token && (ms < 0 || ms > 20)) ms = 20;
#ifdef _WIN32
    if (token_handle) handles[size] = (HANDLE)(intptr_t)token_handle;
    DWORD rc = WaitForMultipleObjects(size + (token_handle != 0), handles, FALSE, ms < 0 ? INFINITE : (DWORD)ms);
    if (rc == WAIT_TIMEOUT) return 0;
    if (rc == WAIT_FAILED) return (int)tn_net_fail((int)GetLastError());
    if (token_handle && rc == WAIT_OBJECT_0 + (DWORD)size) return -NE_CANCELLED;
    return indices[rc - WAIT_OBJECT_0] + 1;
#else
    if (token_handle) handles[size] = (struct pollfd){ (int)token_handle, POLLIN, 0 };
    int rc = poll(handles, (nfds_t)(size + (token_handle != 0)), (int)ms);
    if (rc < 0 && errno != EINTR) return (int)tn_net_fail(errno);
    if (rc <= 0) return 0;
    if (token_handle && handles[size].revents) return -NE_CANCELLED;
    for (int i = 0; i < size; ++i) if (handles[i].revents) return indices[i] + 1;
    return 0;
#endif
}

static int tn_happy_complete(tn_net* net) {
#ifdef _WIN32
    WSANETWORKEVENTS events;
    if (WSAEnumNetworkEvents(net->s, net->ev, &events) != 0) return (int)tn_net_fail(tn_net_err());
    if (!(events.lNetworkEvents & FD_CONNECT)) return 0;
    int error = events.iErrorCode[FD_CONNECT_BIT];
#else
    int error = 0;
    socklen_t length = sizeof error;
    if (getsockopt(net->s, SOL_SOCKET, SO_ERROR, &error, &length) != 0) return (int)tn_net_fail(errno);
#endif
    return error ? (int)tn_net_fail(error) : 1;
}

static int64_t tn_happy_winner(tn_net* net) {
#ifdef _WIN32
    if (WSAEventSelect(net->s, net->ev, 0) != 0 || !WSAResetEvent(net->ev)) return tn_net_fail(tn_net_err());
#endif
    int one = 1;
    if (setsockopt(net->s, IPPROTO_TCP, TCP_NODELAY, (const char*)&one, sizeof one) != 0)
        return tn_net_fail(tn_net_err());
    return (int64_t)(intptr_t)net;
}

static int tn_happy_begin(tn_happy_call* call) {
    int families[2][TN_HAPPY_MAX], lengths[2] = {0}, offsets[2] = {0};
    int family = call->records[0][18] == 6;
    for (int i = 0; i < call->count; ++i) {
        int kind = call->records[i][18] == 6;
        families[kind][lengths[kind]++] = i;
    }
    for (int i = 0; i < call->count; ++i) {
        if (offsets[family] == lengths[family]) family ^= 1;
        call->order[i] = families[family][offsets[family]++];
        family ^= 1;
    }
    call->result = tn_net_init();
    if (call->result < 0) { call->last_code = tn_net_last; return 0; }
    return 1;
}

static int64_t tn_happy_next_wake(const tn_happy_call* call) {
    if (call->next >= call->count) return call->deadline;
    if (call->deadline < 0 || call->next_start < call->deadline) return call->next_start;
    return call->deadline;
}

static void tn_happy_cleanup(tn_happy_call* call, int keep_winner) {
    tn_net** pending = call->pending;
    int winner = keep_winner ? call->winner : -1;
    for (int i = 0; i < call->next; ++i) {
        if (i != winner && pending[i]) tn_net_dispose(pending[i]);
        if (i != winner) pending[i] = NULL;
    }
}

static int tn_happy_step(tn_happy_call* call, int ready) {
    int64_t result;
    for (;;) {
        int stopped = tn_net_stopped(call->deadline, call->token);
        if (stopped) { call->result = -stopped; return 1; }
        int64_t now = tn_clock_monotonic_ns();
        int index;
        if (ready > 0) {
            index = ready - 1; ready = 0;
            result = tn_happy_complete(call->pending[index]);
        } else if (call->next < call->count && (!call->live || now >= call->next_start)) {
            index = call->next++;
            result = tn_happy_start(call->records[call->order[index]], &call->pending[index]);
            if (result >= 0) ++call->live;
            call->next_start = now <= INT64_MAX - TN_HAPPY_DELAY_NS ? now + TN_HAPPY_DELAY_NS : INT64_MAX;
        } else {
            if (call->live) return 0;
            call->result = call->last_failure;
            tn_net_last = call->last_code;
            return 1;
        }
        if (result == 1) {
            stopped = tn_net_stopped(call->deadline, call->token);
            if (stopped) { call->result = -stopped; return 1; }
            result = tn_happy_winner(call->pending[index]);
            if (result >= 0) { call->winner = index; call->result = result; return 1; }
        }
        if (result < 0) {
            call->last_failure = result;
            call->last_code = tn_net_last;
            if (call->pending[index]) {
                tn_net_dispose(call->pending[index]);
                call->pending[index] = NULL;
                --call->live;
            }
        }
    }
}

static int tn_happy_prepare(tn_happy_call* call, const uint8_t* records, int64_t count,
                            int64_t deadline, int64_t token) {
    call->winner = -1; call->last_failure = -NE_REFUSED;
    if (!records || count < 1 || count > TN_HAPPY_MAX || deadline < -1) {
        call->result = -NE_INVALID;
        return 0;
    }
    call->count = (int)count;
    call->deadline = deadline == INT64_MAX ? -1 : deadline;
    call->token = token;
    memcpy(call->records, records, (size_t)count * sizeof call->records[0]);
    return 1;
}

static void tn_happy_run(void* arg) {
    tn_happy_call* call = arg;
    if (!tn_happy_begin(call)) return;
    int64_t token_handle = call->token ? tn_cancel_wait_handle(call->token) : 0;
    int ready = 0;
    while (!tn_happy_step(call, ready)) {
        ready = tn_happy_wait(call->pending, call->next, tn_happy_next_wake(call),
                              token_handle, call->token && !token_handle);
        if (ready < 0) { call->result = ready; break; }
    }
    tn_happy_cleanup(call, 1);
}

int64_t tn_net_happy_connect(const uint8_t* records, int64_t count, int64_t deadline, int64_t token) {
    tn_happy_call call = {0};
    if (tn_happy_prepare(&call, records, count, deadline, token))
        tn_gc_blocking_call(tn_happy_run, &call);
    return call.result;
}

#ifdef TN_NET_ASYNC_RUNTIME
_Static_assert(TN_ASYNC_IO_MAX_WATCHES >= TN_HAPPY_MAX, "each dial candidate needs an event watch");
static int64_t tn_happy_async_probe(void* state, tn_async_io_result* out, tn_async_io_watch_set* watches) {
    tn_happy_call* call = state;
    if (call->result) goto completed;
    if (!call->next && !tn_happy_begin(call)) goto completed;
    int ready = 0;
    while (!tn_happy_step(call, ready)) {
        ready = tn_happy_wait(call->pending, call->next, tn_clock_monotonic_ns(), 0, 0);
        if (ready < 0) { call->result = ready; call->last_code = tn_net_last; break; }
        if (!ready) {
            watches->wake_ns = tn_happy_next_wake(call);
            watches->events = 2;
            for (int i = 0; i < call->next; ++i) if (call->pending[i]) {
#ifdef _WIN32
                watches->handles[watches->count++] = (uintptr_t)call->pending[i]->ev;
#else
                watches->handles[watches->count++] = (uintptr_t)call->pending[i]->s;
#endif
            }
            return 0;
        }
    }
completed:
    tn_happy_cleanup(call, 1);
    out->value = call->result; out->code = call->result == -NE_OTHER ? call->last_code : 0;
    return 1;
}

static void tn_happy_async_destroy(void* state, int64_t mode) {
    tn_happy_call* call = state;
    tn_happy_cleanup(call, mode == 2);
    free(call);
}

uintptr_t tn_net_async_happy_connect_task(const uint8_t* records, int64_t count, int64_t deadline, int64_t token) {
    tn_happy_call* call = calloc(1, sizeof *call);
    if (!call) return 0;
    (void)tn_happy_prepare(call, records, count, deadline, token);
    const tn_async_io_spec spec = {call->deadline, token, NULL, tn_happy_async_destroy};
    return tn_async_io_new_group(&spec, call, tn_happy_async_probe);
}
#endif
