/* Included after net_unix.c. No caller buffer is accessed inside the GC bracket. */
#ifdef __linux__
typedef union {
    struct cmsghdr align;
    unsigned char bytes[CMSG_SPACE(sizeof(int))];
} tn_pass_control;

typedef struct {
    tn_net* channel;
    tn_net* source;
    int write_closed;
    int64_t deadline, token, result, kind;
} tn_pass_call;

static int tn_pass_type(int fd) {
    int type = 0, domain = 0, protocol = 0;
    socklen_t len = sizeof(int);
    if (getsockopt(fd, SOL_SOCKET, SO_TYPE, &type, &len) != 0 || type != SOCK_STREAM) return 0;
    len = sizeof(int);
    if (getsockopt(fd, SOL_SOCKET, SO_DOMAIN, &domain, &len) != 0) return 0;
    len = sizeof(int);
    if (getsockopt(fd, SOL_SOCKET, SO_PROTOCOL, &protocol, &len) != 0) return 0;
    struct sockaddr_storage peer;
    len = sizeof peer;
    if (getpeername(fd, (struct sockaddr*)&peer, &len) != 0) return 0;
    if (domain == AF_UNIX && protocol == 0) return 1;
    if ((domain == AF_INET || domain == AF_INET6) && protocol == IPPROTO_TCP) return 3;
    return 0;
}

static int tn_pass_extract(struct msghdr* message) {
    int fd = -1, invalid = (message->msg_flags & MSG_CTRUNC) != 0;
    for (struct cmsghdr* part = CMSG_FIRSTHDR(message); part; part = CMSG_NXTHDR(message, part)) {
        size_t offset = (unsigned char*)part - (unsigned char*)message->msg_control;
        if (part->cmsg_len < CMSG_LEN(0) || part->cmsg_len > message->msg_controllen - offset) {
            invalid = 1; break;
        }
        if (part->cmsg_level != SOL_SOCKET || part->cmsg_type != SCM_RIGHTS) { invalid = 1; continue; }
        size_t bytes = part->cmsg_len - CMSG_LEN(0);
        if (bytes != sizeof(int)) invalid = 1;
        for (size_t i = 0; i + sizeof(int) <= bytes; i += sizeof(int)) {
            int received;
            memcpy(&received, CMSG_DATA(part) + i, sizeof received);
            if (fd < 0) fd = received;
            else { close(received); invalid = 1; }
        }
    }
    if (invalid && fd >= 0) { close(fd); return -1; }
    return fd;
}

static int64_t tn_pass_receive(tn_pass_call* call, struct msghdr* message, unsigned char marker) {
    int fd = tn_pass_extract(message);
    if (fd < 0) return -NE_INVALID;
    int type = tn_pass_type(fd);
    if (!type || (marker != 0xd0 && marker != 0xd1)) { close(fd); return -NE_INVALID; }
    /* SCM_RIGHTS shares the open file description. Avoid changing its status flags.
       The stream I/O helpers use MSG_DONTWAIT, and recvmsg installed FD_CLOEXEC. */
    tn_net* stream = calloc(1, sizeof *stream);
    if (!stream) { close(fd); return tn_net_fail(ENOMEM); }
    stream->s = fd; stream->refs = 1;
    call->kind = type + (marker == 0xd1);
    return (int64_t)(intptr_t)stream;
}

static void tn_pass_run(void* arg) {
    tn_pass_call* call = arg;
    for (;;) {
        int stopped = tn_net_stopped(call->deadline, call->token);
        if (stopped) { call->result = -stopped; return; }
        unsigned char marker = (unsigned char)(0xd0 + call->write_closed);
        tn_pass_control control = {0};
        struct iovec data = {&marker, 1};
        struct msghdr message = {0};
        message.msg_iov = &data; message.msg_iovlen = 1;
        message.msg_control = control.bytes; message.msg_controllen = sizeof control.bytes;
        ssize_t result;
        if (call->source) {
            struct cmsghdr* part = CMSG_FIRSTHDR(&message);
            part->cmsg_level = SOL_SOCKET; part->cmsg_type = SCM_RIGHTS;
            part->cmsg_len = CMSG_LEN(sizeof(int));
            memcpy(CMSG_DATA(part), &call->source->s, sizeof(int));
            result = sendmsg(call->channel->s, &message, MSG_DONTWAIT | MSG_NOSIGNAL);
        } else {
            result = recvmsg(call->channel->s, &message, MSG_DONTWAIT | MSG_CMSG_CLOEXEC);
        }
        if (result == 1) {
            call->result = call->source ? 0 : tn_pass_receive(call, &message, marker);
            return;
        }
        if (result == 0) { call->result = -NE_NOTCONN; return; }
        if (errno == EINTR) continue;
        if (errno != EAGAIN && errno != EWOULDBLOCK) { call->result = tn_net_fail(errno); return; }
        stopped = tn_net_wait(call->channel, call->source ? TN_WR : TN_RD, call->deadline, call->token);
        if (stopped) { call->result = -stopped; return; }
    }
}
#endif

int64_t tn_net_pass_socket(int64_t channel, int64_t source, int64_t write_closed,
                           int64_t deadline, int64_t token, int64_t* kind) {
#ifdef __linux__
    if (!channel || source < 0 || (write_closed != 0 && write_closed != 1) ||
        (!source && !kind)) return -NE_INVALID;
    tn_pass_call call = {0};
    call.channel = (tn_net*)(intptr_t)channel;
    call.source = (tn_net*)(intptr_t)source;
    call.write_closed = (int)write_closed;
    call.deadline = deadline == INT64_MAX ? -1 : deadline;
    call.token = token;
    tn_gc_blocking_call(tn_pass_run, &call);
    if (!source && call.result >= 0) *kind = call.kind;
    return call.result;
#else
    (void)channel; (void)source; (void)write_closed; (void)deadline; (void)token; (void)kind;
    return -NE_UNSUPPORTED;
#endif
}
