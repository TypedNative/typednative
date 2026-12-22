/* Phase51 §2.47. Concatenated after net_dns.c: one worker owns each channel,
   its socket observations, callbacks and destruction. No caller pointer escapes. */
#include <ares.h>

#ifdef TN_TEST_DNS_CARES
static int64_t tn_dns_cares_stats[6];
#define TN_CARES_STAT(i, n) __atomic_add_fetch(&tn_dns_cares_stats[i], (n), __ATOMIC_SEQ_CST)
int64_t tn_dns_cares_test_stats(int64_t field) {
    return field >= 0 && field < 6 ? __atomic_load_n(&tn_dns_cares_stats[field], __ATOMIC_SEQ_CST) : -1;
}
#else
#define TN_CARES_STAT(i, n) ((void)0)
#endif

typedef struct tn_cares_socket {
    ares_socket_t fd;
    int readable, writable;
#ifdef _WIN32
    WSAEVENT event;
    PTP_WAIT wait;
#endif
    struct tn_cares_socket* next;
} tn_cares_socket;
typedef struct {
    tn_dns_job* job;
    ares_channel_t* channel;
    tn_cares_socket* sockets;
    int done, error, native_error;
#ifdef _WIN32
    HANDLE wake;
#endif
} tn_cares_query;

static int tn_dns_cares_numeric(const char* name, tn_dns_endpoint* out, int64_t port) {
    memset(out, 0, sizeof *out);
#ifdef _WIN32
    if (InetPtonA(AF_INET, name, out->bytes) == 1) out->family = 4;
    else if (InetPtonA(AF_INET6, name, out->bytes) == 1) out->family = 6;
#else
    if (inet_pton(AF_INET, name, out->bytes) == 1) out->family = 4;
    else if (inet_pton(AF_INET6, name, out->bytes) == 1) out->family = 6;
#endif
    out->bytes[16] = (uint8_t)port; out->bytes[17] = (uint8_t)(port >> 8);
    return out->family;
}
static int tn_dns_cares_hostname(const uint8_t* name, int64_t len) {
    if (!name || len < 1 || len > 253) return 0;
    int label = 0;
    for (int64_t i = 0; i < len; i++) {
        uint8_t c = name[i];
        if (c == '.') {
            if (!label || name[i - 1] == '-') return 0;
            label = 0;
        } else {
            int alnum = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9');
            if ((!alnum && c != '-') || (!label && c == '-') || ++label > 63) return 0;
        }
    }
    return label && name[len - 1] != '-';
}

static int tn_dns_cares_valid(const uint8_t* name, int64_t len) {
    if (!name || len < 1 || len > 1024) return 0;
    char text[1025]; memcpy(text, name, (size_t)len); text[len] = 0;
    tn_dns_endpoint numeric;
    if (tn_dns_cares_numeric(text, &numeric, 0)) return 1;
    return tn_dns_cares_hostname(name, len - (name[len - 1] == '.'));
}

/* The request record holds transport, ndots, suffix count, server family,
   a 16-byte numeric address and little-endian port, then length-prefixed suffixes. */
static int tn_dns_options_copy(tn_dns_options* out,const uint8_t* data,int64_t len) {
    if (!data && !len) return 1;
    if (!data || len < 22 || len > 22 + 6 * 254 || data[0] > 1 || data[1] > 15 || data[2] > 6) return 0;
    out->tcp = data[0]; out->ndots = data[1]; out->count = data[2];
    int family = data[3];
    unsigned port = data[20] | ((unsigned)data[21] << 8);
    if (family) {
        if ((family != 4 && family != 6) || !port) return 0;
        int width = family == 4 ? 4 : 16;
        uint8_t nonzero = 0;
        for (int i = 0; i < width; ++i) nonzero |= data[4+i];
        if (!nonzero || (family == 4 ? data[4] >= 224 : data[4] == 255)) return 0;
        char ip[INET6_ADDRSTRLEN];
        union { struct in_addr v4; struct in6_addr v6; } address;
        memcpy(&address, data + 4, (size_t)width);
#ifdef _WIN32
        if (!InetNtopA(family == 4 ? AF_INET : AF_INET6, &address, ip, sizeof ip)) return 0;
#else
        if (!inet_ntop(family == 4 ? AF_INET : AF_INET6, &address, ip, sizeof ip)) return 0;
#endif
        int n = snprintf(out->server, sizeof out->server, "[%s]:%u", ip, port);
        if (n <= 0 || n >= (int)sizeof out->server) return 0;
    } else if (port) return 0;
    int64_t offset = 22;
    for (int i = 0; i < out->count; ++i) {
        if (offset >= len) return 0;
        int length = data[offset++];
        if (length > len - offset || !tn_dns_cares_hostname(data + offset, length)) return 0;
        memcpy(out->domains[i], data + offset, (size_t)length);
        out->domains[i][length] = 0; offset += length;
    }
    return offset == len;
}

/* Initialization is process-lifetime, like the existing DNS pool. Never unload
   a provider while another worker can be executing its callbacks. */
static int tn_dns_cares_init(void) {
    static int initialized;
    tn_dns_lock(&tn_dns_init_lock);
    int rc = initialized ? ARES_SUCCESS : ares_library_init(ARES_LIB_INIT_ALL);
    if (rc == ARES_SUCCESS) initialized = 1;
    tn_dns_unlock(&tn_dns_init_lock);
    return rc;
}

#ifdef _WIN32
static VOID CALLBACK tn_dns_cares_wake(PTP_CALLBACK_INSTANCE instance, void* context, PTP_WAIT wait, TP_WAIT_RESULT result) {
    (void)instance; (void)wait; (void)result;
    tn_cares_query* q = (tn_cares_query*)context;
    SetEvent(q->wake);
}
#endif
static void tn_dns_cares_socket_free(tn_cares_socket* socket) {
#ifdef _WIN32
    if (socket->wait) {
        SetThreadpoolWait(socket->wait, 0, 0);
        WaitForThreadpoolWaitCallbacks(socket->wait, TRUE);
        CloseThreadpoolWait(socket->wait);
    }
    if (socket->event != WSA_INVALID_EVENT) WSACloseEvent(socket->event);
#endif
    free(socket);
}
static void tn_dns_cares_socket_state(void* state, ares_socket_t fd, int readable, int writable) {
    tn_cares_query* q = (tn_cares_query*)state;
    int saved_errno = errno;
#ifdef _WIN32
    int saved_wsa = WSAGetLastError();
#endif
    tn_cares_socket** link = &q->sockets;
    while (*link && (*link)->fd != fd) link = &(*link)->next;
    if (!readable && !writable) {
        if (*link) {
            tn_cares_socket* socket = *link; *link = socket->next;
            tn_dns_cares_socket_free(socket);
        }
    } else {
        if (!*link) {
            tn_cares_socket* socket = (tn_cares_socket*)calloc(1, sizeof *socket);
            if (!socket) { q->error = ARES_ENOMEM; goto done; }
            socket->fd = fd;
#ifdef _WIN32
            socket->event = WSACreateEvent();
            if (socket->event == WSA_INVALID_EVENT) { free(socket); q->error = ARES_ENOMEM; goto done; }
            socket->wait = CreateThreadpoolWait(tn_dns_cares_wake, q, 0);
            if (!socket->wait) { tn_dns_cares_socket_free(socket); q->error = ARES_ENOMEM; goto done; }
#endif
            *link = socket;
        }
        (*link)->readable = readable; (*link)->writable = writable;
#ifdef _WIN32
        long events = FD_CLOSE | (readable ? FD_READ : 0) | (writable ? FD_WRITE | FD_CONNECT : 0);
        if (WSAEventSelect(fd, (*link)->event, events) == SOCKET_ERROR) {
            q->error = ARES_ESERVFAIL; q->native_error = WSAGetLastError();
        }
#endif
    }
done:
    errno = saved_errno;
#ifdef _WIN32
    WSASetLastError(saved_wsa);
#endif
}

static void tn_dns_cares_complete(void* state, int status, int timeouts, struct ares_addrinfo* result) {
    (void)timeouts;
    tn_cares_query* q = (tn_cares_query*)state;
    tn_dns_job* j = q->job;
    TN_CARES_STAT(5, 1);
    q->done = 1; q->error = status;
    if (status == ARES_SUCCESS) {
        int64_t count = 0;
        for (struct ares_addrinfo_node* a = result ? result->nodes : 0; a; a = a->ai_next) {
            if (a->ai_addr && ((a->ai_family == AF_INET && a->ai_addrlen >= (ares_socklen_t)sizeof(struct sockaddr_in)) ||
                (a->ai_family == AF_INET6 && a->ai_addrlen >= (ares_socklen_t)sizeof(struct sockaddr_in6)))) count++;
        }
        if (!count) q->error = ARES_ENODATA;
        else if ((uint64_t)count > SIZE_MAX / sizeof *j->endpoints ||
            !(j->endpoints = (tn_dns_endpoint*)calloc((size_t)count, sizeof *j->endpoints))) q->error = ARES_ENOMEM;
        else {
            for (struct ares_addrinfo_node* a = result->nodes; a; a = a->ai_next) {
                if (!a->ai_addr) continue;
                tn_dns_endpoint* endpoint = &j->endpoints[j->count];
                if (a->ai_family == AF_INET && a->ai_addrlen >= (ares_socklen_t)sizeof(struct sockaddr_in)) {
                    endpoint->family = 4; memcpy(endpoint->bytes, &((struct sockaddr_in*)a->ai_addr)->sin_addr, 4);
                } else if (a->ai_family == AF_INET6 && a->ai_addrlen >= (ares_socklen_t)sizeof(struct sockaddr_in6)) {
                    struct sockaddr_in6* addr = (struct sockaddr_in6*)a->ai_addr;
                    endpoint->family = 6; memcpy(endpoint->bytes, &addr->sin6_addr, 16);
                    for (int k = 0; k < 4; k++) endpoint->bytes[20+k] = (uint8_t)(addr->sin6_scope_id >> (8*k));
                } else continue;
                endpoint->bytes[16] = (uint8_t)j->port; endpoint->bytes[17] = (uint8_t)(j->port >> 8);
                j->count++;
            }
        }
    }
    if (result) ares_freeaddrinfo(result);
}

static int tn_dns_cares_timeout(tn_cares_query* q) {
    struct timeval tv;
    struct timeval* timeout = ares_timeout(q->channel, 0, &tv);
    int64_t ms = timeout ? (int64_t)timeout->tv_sec * 1000 + (timeout->tv_usec + 999) / 1000 : INT_MAX;
    if (q->job->deadline >= 0) {
        int64_t left = q->job->deadline - tn_clock_monotonic_ns();
        int64_t remaining = left <= 0 ? 0 : left / 1000000 + (left % 1000000 != 0);
        if (remaining < ms) ms = remaining;
    }
    return ms < 0 ? 0 : ms > INT_MAX ? INT_MAX : (int)ms;
}
static int tn_dns_cares_stopped(tn_dns_job* j) {
#ifdef _WIN32
    if (WaitForSingleObject(j->cancel.event, 0) == WAIT_OBJECT_0) return NE_CANCELLED;
#else
    struct pollfd fd = {j->cancel.pipe[0], POLLIN, 0};
    if (poll(&fd, 1, 0) > 0 && fd.revents) return NE_CANCELLED;
#endif
    return tn_net_stopped(j->deadline, 0);
}

/* Build one stable fd snapshot: processing may synchronously remove/add socket
   nodes, so never keep a node pointer across a provider call. */
static void tn_dns_cares_turn(tn_cares_query* q) {
    size_t count = 0;
    for (tn_cares_socket* s = q->sockets; s; s = s->next) count++;
    if (count > SIZE_MAX / sizeof(ares_fd_events_t) - 1) { q->error = ARES_ENOMEM; return; }
    ares_fd_events_t* events = (ares_fd_events_t*)calloc(count + 1, sizeof *events);
    if (!events) { q->error = ARES_ENOMEM; return; }
    size_t ready = 0;
#ifdef _WIN32
    ResetEvent(q->wake);
    for (tn_cares_socket* s = q->sockets; s; s = s->next) {
        WSANETWORKEVENTS seen;
        if (WSAEnumNetworkEvents(s->fd, s->event, &seen) == SOCKET_ERROR) {
            q->error = ARES_ESERVFAIL; q->native_error = WSAGetLastError(); break;
        }
        unsigned mask = 0;
        if (seen.lNetworkEvents & (FD_READ | FD_CLOSE)) mask |= ARES_FD_EVENT_READ;
        if (seen.lNetworkEvents & (FD_WRITE | FD_CONNECT | FD_CLOSE)) mask |= ARES_FD_EVENT_WRITE;
        if (mask) { events[ready].fd = s->fd; events[ready++].events = mask; }
        SetThreadpoolWait(s->wait, s->event, 0);
    }
    if (!ready && !q->error) {
        HANDLE handles[2] = {q->job->cancel.event, q->wake};
        DWORD rc = WaitForMultipleObjects(2, handles, FALSE, (DWORD)tn_dns_cares_timeout(q));
        if (rc != WAIT_OBJECT_0 && rc != WAIT_OBJECT_0 + 1 && rc != WAIT_TIMEOUT) {
            q->error = ARES_ESERVFAIL; q->native_error = (int)GetLastError();
        }
        /* A socket wake is collected on the next turn. Timeouts still advance
           the channel here; the retained socket events prevent a lost wake. */
    }
#else
    struct pollfd* fds = (struct pollfd*)calloc(count + 1, sizeof *fds);
    if (!fds) { free(events); q->error = ARES_ENOMEM; return; }
    fds[0].fd = q->job->cancel.pipe[0]; fds[0].events = POLLIN;
    size_t index = 1;
    for (tn_cares_socket* s = q->sockets; s; s = s->next, index++) {
        fds[index].fd = s->fd; fds[index].events = (short)((s->readable ? POLLIN : 0) | (s->writable ? POLLOUT : 0));
    }
    int rc = poll(fds, (nfds_t)(count + 1), tn_dns_cares_timeout(q));
    if (rc < 0 && errno != EINTR) { q->error = ARES_ESERVFAIL; q->native_error = errno; }
    if (rc > 0) {
        for (index = 1; index <= count; index++) {
            unsigned mask = 0;
            if (fds[index].revents & (POLLIN | POLLERR | POLLHUP | POLLNVAL)) mask |= ARES_FD_EVENT_READ;
            if (fds[index].revents & (POLLOUT | POLLERR | POLLHUP | POLLNVAL)) mask |= ARES_FD_EVENT_WRITE;
            if (mask) { events[ready].fd = fds[index].fd; events[ready++].events = mask; }
        }
    }
    free(fds);
#endif
    if (!q->error && !tn_dns_cares_stopped(q->job)) {
        int rc = ares_process_fds(q->channel, events, ready, ARES_PROCESS_FLAG_NONE);
        if (rc != ARES_SUCCESS) q->error = rc;
    }
    free(events);
}

static void tn_dns_cares_lookup(tn_dns_job* j) {
    tn_dns_endpoint numeric;
    if (tn_dns_cares_numeric(j->name, &numeric, j->port)) {
        j->endpoints = (tn_dns_endpoint*)calloc(1, sizeof *j->endpoints);
        if (!j->endpoints) { j->result = -NE_OTHER; j->raw = ENOMEM; return; }
        *j->endpoints = numeric; j->count = 1; j->result = 0; return;
    }
    tn_cares_query q; memset(&q, 0, sizeof q); q.job = j;
    q.error = tn_dns_cares_init();
    if (q.error != ARES_SUCCESS) goto done;
#ifdef _WIN32
    q.wake = CreateEventW(0, TRUE, FALSE, 0);
    if (!q.wake) { q.error = ARES_ENOMEM; goto done; }
#endif
    struct ares_options options; memset(&options, 0, sizeof options);
    int mask = ARES_OPT_FLAGS | ARES_OPT_LOOKUPS | ARES_OPT_SOCK_STATE_CB;
    options.flags = ARES_FLAG_NOALIASES;
    if (j->options.tcp) options.flags |= ARES_FLAG_USEVC;
    char* domains[6];
    if (!j->options.count) options.flags |= ARES_FLAG_NOSEARCH;
    else {
        for (int i=0; i<j->options.count; ++i) domains[i]=j->options.domains[i];
        options.domains = domains; options.ndomains = j->options.count; options.ndots = j->options.ndots;
        mask |= ARES_OPT_DOMAINS | ARES_OPT_NDOTS;
    }
    options.lookups = (char*)"b";
    options.sock_state_cb = tn_dns_cares_socket_state; options.sock_state_cb_data = &q;
    q.error = ares_init_options(&q.channel, &options, mask);
    if (q.error != ARES_SUCCESS) goto done;
    TN_CARES_STAT(0, 1); TN_CARES_STAT(1, 1);
#ifdef TN_TEST_DNS_CARES
#ifdef _WIN32
    char server[512];
    DWORD server_len = GetEnvironmentVariableA("TN_DNS_CARES_TEST_SERVER", server, sizeof server);
    if (server_len >= sizeof server) q.error = ARES_EBADSTR;
    else if (server_len) q.error = ares_set_servers_ports_csv(q.channel, server);
#else
    const char* server = getenv("TN_DNS_CARES_TEST_SERVER");
    if (server && *server) q.error = ares_set_servers_ports_csv(q.channel, server);
#endif
#endif
    if (!q.error && j->options.server[0]) {
        q.error = ares_set_servers_ports_csv(q.channel, j->options.server);
        if (!q.error) {
            char* configured = ares_get_servers_csv(q.channel);
            if (!configured) q.error = ARES_ENOMEM;
            else {
                if (!*configured) q.error = ARES_ENODATA;
                ares_free_string(configured);
            }
        }
    }
    int stopped = tn_dns_cares_stopped(j);
    if (!q.error && !stopped) {
        char port[6]; snprintf(port, sizeof port, "%u", (unsigned)j->port);
        struct ares_addrinfo_hints hints; memset(&hints, 0, sizeof hints);
        hints.ai_family = AF_UNSPEC; hints.ai_socktype = SOCK_STREAM;
        hints.ai_flags = ARES_AI_NOSORT | ARES_AI_NUMERICSERV;
        TN_CARES_STAT(3, 1);
        ares_getaddrinfo(q.channel, j->name, port, &hints, tn_dns_cares_complete, &q);
        while (!q.done && !q.error && !(stopped = tn_dns_cares_stopped(j))) tn_dns_cares_turn(&q);
        /* Cancellation wins a concurrent completion at this boundary. The
           attached caller also rechecks its original token/deadline. */
        if (!stopped) stopped = tn_dns_cares_stopped(j);
    }
    int error = q.error;
    if (stopped || !q.done) { TN_CARES_STAT(4, 1); ares_cancel(q.channel); }
    ares_destroy(q.channel);
    TN_CARES_STAT(2, 1); TN_CARES_STAT(1, -1);
    q.channel = 0; q.error = error;
    if (stopped) { j->result = -stopped; goto cleanup; }
done:
    if (q.error == ARES_SUCCESS) j->result = 0;
    else if (q.error == ARES_ENODATA || q.error == ARES_ENOTFOUND) j->result = -NE_NOTAVAIL;
    else if (q.error == ARES_ECANCELLED) j->result = -NE_CANCELLED;
    else {
        j->result = -NE_OTHER;
        j->raw = q.error == ARES_ENOMEM ? ENOMEM : q.native_error ? q.native_error : q.error;
    }
cleanup:
    while (q.sockets) {
        tn_cares_socket* socket = q.sockets; q.sockets = socket->next; tn_dns_cares_socket_free(socket);
    }
#ifdef _WIN32
    if (q.wake) CloseHandle(q.wake);
#endif
}

/* One A or AAAA message for an authenticated DNS transport. The caller provides
   framing and its transaction ID. It owns both the input and output buffers. */
int64_t tn_net_dns_wire_query(const uint8_t* name, int64_t length, int64_t family, int64_t id,
                              uint8_t* out, int64_t capacity) {
    if (!name || length < 1 || length > 254 || (family != 4 && family != 6) ||
        id < 0 || id > UINT16_MAX || !out || capacity < 0) return -NE_INVALID;
    if (name[length - 1] == '.') --length;
    if (!tn_dns_cares_hostname(name, length)) return -NE_INVALID;
    char host[254];
    memcpy(host, name, (size_t)length);
    host[length] = 0;

    ares_dns_record_t* query = NULL;
    unsigned char* wire = NULL;
    size_t size = 0;
    ares_dns_rec_type_t type = family == 4 ? ARES_REC_TYPE_A : ARES_REC_TYPE_AAAA;
    ares_status_t status = ares_dns_record_create(&query, (uint16_t)id, ARES_FLAG_RD,
                                                  ARES_OPCODE_QUERY, ARES_RCODE_NOERROR);
    if (status == ARES_SUCCESS) status = ares_dns_record_query_add(query, host, type, ARES_CLASS_IN);
    if (status == ARES_SUCCESS) status = ares_dns_write(query, &wire, &size);
    int64_t result;
    if (status == ARES_ENOMEM) result = tn_net_fail(ENOMEM);
    else if (status != ARES_SUCCESS) result = -NE_STATE;
    else if ((int64_t)size > capacity) result = -NE_TOOBIG;
    else {
        memcpy(out, wire, size);
        result = (int64_t)size;
    }
    ares_free_string(wire);
    ares_dns_record_destroy(query);
    return result;
}

static int tn_dns_wire_name_eq(const char* a, const char* b) {
    if (!a || !b) return 0;
    while (*a && *b) {
        unsigned char x = (unsigned char)*a++, y = (unsigned char)*b++;
        if (x >= 'A' && x <= 'Z') x += 'a' - 'A';
        if (y >= 'A' && y <= 'Z') y += 'a' - 'A';
        if (x != y) return 0;
    }
    return *a == *b;
}

static const char* tn_dns_wire_canonical(const ares_dns_record_t* reply, const char* host, size_t count) {
    /* A chain can be returned in any order. Bound traversal for cycles and malformed chains. */
    for (int hop = 0; hop <= 16; ++hop) {
        const char* target = NULL;
        for (size_t i = 0; i < count; ++i) {
            const ares_dns_rr_t* rr = ares_dns_record_rr_get_const(reply, ARES_SECTION_ANSWER, i);
            if (ares_dns_rr_get_class(rr) != ARES_CLASS_IN || ares_dns_rr_get_type(rr) != ARES_REC_TYPE_CNAME ||
                !tn_dns_wire_name_eq(ares_dns_rr_get_name(rr), host)) continue;
            const char* next = ares_dns_rr_get_str(rr, ARES_RR_CNAME_CNAME);
            if (!next || !*next || (target && !tn_dns_wire_name_eq(target, next))) return NULL;
            target = next;
        }
        if (!target) return host;
        host = target;
    }
    return NULL;
}

static int64_t tn_dns_wire_extract(const ares_dns_record_t* query, const ares_dns_record_t* reply,
                                   uint8_t* out, size_t capacity) {
    const char *name, *question;
    ares_dns_rec_type_t type, question_type;
    ares_dns_class_t rrclass, question_class;
    unsigned short flags = ares_dns_record_get_flags(reply);
    if (ares_dns_record_get_id(query) != ares_dns_record_get_id(reply) ||
        ares_dns_record_get_opcode(query) != ARES_OPCODE_QUERY ||
        ares_dns_record_get_opcode(reply) != ARES_OPCODE_QUERY ||
        (ares_dns_record_get_flags(query) & ARES_FLAG_QR) ||
        (flags & (ARES_FLAG_QR | ARES_FLAG_TC)) != ARES_FLAG_QR ||
        ares_dns_record_query_cnt(query) != 1 || ares_dns_record_query_cnt(reply) != 1 ||
        ares_dns_record_query_get(query, 0, &name, &type, &rrclass) != ARES_SUCCESS ||
        ares_dns_record_query_get(reply, 0, &question, &question_type, &question_class) != ARES_SUCCESS ||
        rrclass != ARES_CLASS_IN || question_class != rrclass || question_type != type ||
        (type != ARES_REC_TYPE_A && type != ARES_REC_TYPE_AAAA) ||
        !tn_dns_wire_name_eq(name, question)) return -NE_STATE;
    ares_dns_rcode_t rcode = ares_dns_record_get_rcode(reply);
    if (rcode == ARES_RCODE_NXDOMAIN) return 0;
    if (rcode != ARES_RCODE_NOERROR) return -NE_STATE;

    size_t count = ares_dns_record_rr_cnt(reply, ARES_SECTION_ANSWER);
    const char* canonical = tn_dns_wire_canonical(reply, name, count);
    if (!canonical) return -NE_STATE;
    size_t width = type == ARES_REC_TYPE_A ? 4 : 16;
    size_t used = 0;
    for (size_t i = 0; i < count; ++i) {
        const ares_dns_rr_t* rr = ares_dns_record_rr_get_const(reply, ARES_SECTION_ANSWER, i);
        if (ares_dns_rr_get_type(rr) != type || ares_dns_rr_get_class(rr) != ARES_CLASS_IN ||
            !tn_dns_wire_name_eq(ares_dns_rr_get_name(rr), canonical)) continue;
        const void* addr = type == ARES_REC_TYPE_A
            ? (const void*)ares_dns_rr_get_addr(rr, ARES_RR_A_ADDR)
            : (const void*)ares_dns_rr_get_addr6(rr, ARES_RR_AAAA_ADDR);
        if (!addr) return -NE_STATE;
        if (capacity - used < width) return -NE_TOOBIG;
        memcpy(out + used, addr, width);
        used += width;
    }
    return (int64_t)(used / width);
}

/* Returns the count of packed addresses of the question's family. Zero also
   represents a negative answer, so an absent family can coexist with the other. */
int64_t tn_net_dns_wire_addresses(const uint8_t* query, int64_t query_len, const uint8_t* reply, int64_t reply_len,
                                  uint8_t* out, int64_t capacity) {
    if (!query || query_len < 12 || query_len > 271 || !reply || reply_len < 12 || reply_len > UINT16_MAX ||
        !out || capacity < 0 || (uint64_t)capacity > SIZE_MAX) return -NE_INVALID;
    ares_dns_record_t *request = NULL, *response = NULL;
    ares_status_t status = ares_dns_parse(query, (size_t)query_len, 0, &request);
    if (status == ARES_SUCCESS) status = ares_dns_parse(reply, (size_t)reply_len, 0, &response);
    int64_t result = status == ARES_SUCCESS
        ? tn_dns_wire_extract(request, response, out, (size_t)capacity)
        : status == ARES_ENOMEM ? tn_net_fail(ENOMEM) : -NE_STATE;
    ares_dns_record_destroy(response);
    ares_dns_record_destroy(request);
    return result;
}
