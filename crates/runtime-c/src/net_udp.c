/* Phase 51 rev 40/41: included after net.c, sharing the private socket/error/wait helpers. */
#include <limits.h>
#ifndef _WIN32
#include <sys/uio.h>
#else
#include <mstcpip.h>
#endif

typedef struct {
    int operation, type;
    int protocol;
    const uint8_t* address; const uint8_t* data; uint8_t* buffer; uint8_t* from; uint8_t* info;
    int64_t handle, family, port, scope, bind_flags, backlog, length, timeout_ms, token, result;
} tn_udp_call;
enum { TN_UDP_BIND, TN_UDP_SEND, TN_UDP_RECV };
enum { TN_BIND_V6_ONLY = 1, TN_BIND_REUSE_PORT = 2, TN_BIND_FAST_OPEN = 4 };
static void tn_udp_close_raw(tn_sock s) {
#ifdef _WIN32
    closesocket(s);
#else
    close(s);
#endif
}
static int64_t tn_udp_address(const struct sockaddr_storage* ss, uint8_t* out) {
    uint16_t port; uint32_t scope = 0; int family;
    memset(out, 0, 24);
    if (ss->ss_family == AF_INET) {
        const struct sockaddr_in* a = (const struct sockaddr_in*)ss;
        memcpy(out, &a->sin_addr, 4); port = ntohs(a->sin_port); family = 4;
    } else if (ss->ss_family == AF_INET6) {
        const struct sockaddr_in6* a = (const struct sockaddr_in6*)ss;
        memcpy(out, &a->sin6_addr, 16); port = ntohs(a->sin6_port); scope = a->sin6_scope_id; family = 6;
    } else return -NE_UNSUPPORTED;
    out[16] = (uint8_t)port; out[17] = (uint8_t)(port >> 8);
    out[20] = (uint8_t)scope; out[21] = (uint8_t)(scope >> 8); out[22] = (uint8_t)(scope >> 16); out[23] = (uint8_t)(scope >> 24);
    return family;
}
#if defined(IP_PKTINFO) && defined(IPV6_PKTINFO) && (defined(_WIN32) || defined(IPV6_RECVPKTINFO))
#define TN_UDP_PACKET_INFO 1

static int64_t tn_udp_encode_packet_info(uint8_t* out, const void* bytes, int family,
                                         uint32_t index, uint16_t port) {
    const unsigned char* address = bytes;
    if (family == 6 && IN6_IS_ADDR_V4MAPPED((const struct in6_addr*)bytes)) {
        address += 12;
        family = 4;
    }
    if (index == 0) return -NE_STATE;
    memset(out, 0, 24);
    memcpy(out, address, family == 4 ? 4 : 16);
    out[16] = (uint8_t)port; out[17] = (uint8_t)(port >> 8); out[18] = (uint8_t)family;
    for (int i = 0; i < 4; ++i) out[20 + i] = (uint8_t)(index >> (8 * i));
    return 0;
}
#endif

int64_t tn_net_udp_enable_packet_info(int64_t handle) {
#ifndef TN_UDP_PACKET_INFO
    (void)handle;
    return -NE_UNSUPPORTED;
#else
    tn_net* n = (tn_net*)(intptr_t)handle;
    if (!n) return -NE_INVALID;
    if (n->packet_info_port) return 0;
    struct sockaddr_storage bound;
    int enabled = 1, v6_only = 0;
    uint8_t local[24];
#ifdef _WIN32
    int size = sizeof bound, only_size = sizeof v6_only;
    GUID id = WSAID_WSARECVMSG;
    LPFN_WSARECVMSG recvmsg;
    DWORD bytes;
    if (WSAIoctl(n->s, SIO_GET_EXTENSION_FUNCTION_POINTER, &id, sizeof id, &recvmsg, sizeof recvmsg,
                 &bytes, NULL, NULL) != 0) return tn_net_fail(tn_net_err());
    const int ipv6_option = IPV6_PKTINFO;
#else
    socklen_t size = sizeof bound, only_size = sizeof v6_only;
    const int ipv6_option = IPV6_RECVPKTINFO;
#endif
    if (getsockname(n->s, (struct sockaddr*)&bound, &size) != 0) return tn_net_fail(tn_net_err());
    int64_t family = tn_udp_address(&bound, local);
    if (family < 0) return family;
    uint16_t port = local[16] | (uint16_t)local[17] << 8;
    if (!port) return -NE_STATE;
    if (family == 6 &&
        (getsockopt(n->s, IPPROTO_IPV6, IPV6_V6ONLY, (char*)&v6_only, &only_size) != 0 ||
         setsockopt(n->s, IPPROTO_IPV6, ipv6_option, (const char*)&enabled, sizeof enabled) != 0))
        return tn_net_fail(tn_net_err());
    if ((family == 4 || !v6_only) &&
        setsockopt(n->s, IPPROTO_IP, IP_PKTINFO, (const char*)&enabled, sizeof enabled) != 0)
        return tn_net_fail(tn_net_err());
#ifdef _WIN32
    n->recvmsg = recvmsg;
#endif
    n->packet_info_port = port;
    return 0;
#endif
}

/* A negative typed result with error == 0 is terminal; a native error may be retried. */
static int64_t tn_udp_recv_packet_once(tn_net* n, uint8_t* data, int length,
                                      uint8_t* from, uint8_t* info, int* error) {
#ifndef TN_UDP_PACKET_INFO
    (void)n; (void)data; (void)length; (void)from; (void)info; (void)error;
    return -NE_UNSUPPORTED;
#else
    if (!n->packet_info_port) return -NE_STATE;
    struct sockaddr_storage address;
    char empty;
    int64_t count, metadata = -NE_STATE;
#ifdef _WIN32
    union { WSACMSGHDR align; char bytes[128]; } control;
    WSABUF buffer = {(ULONG)length, data ? (char*)data : &empty};
    WSAMSG message = {0};
    message.name = (struct sockaddr*)&address; message.namelen = sizeof address;
    message.lpBuffers = &buffer; message.dwBufferCount = 1;
    message.Control.buf = control.bytes; message.Control.len = sizeof control.bytes;
    DWORD received = 0;
    if (n->recvmsg(n->s, &message, &received, NULL, NULL) != 0) { *error = tn_net_err(); return -1; }
    if (message.dwFlags & MSG_TRUNC) return -NE_TOOBIG;
    if (message.dwFlags & MSG_CTRUNC) return -NE_STATE;
    count = received;
    for (WSACMSGHDR* field = WSA_CMSG_FIRSTHDR(&message); field; field = WSA_CMSG_NXTHDR(&message, field)) {
        if (field->cmsg_level == IPPROTO_IP && field->cmsg_type == IP_PKTINFO &&
            field->cmsg_len >= WSA_CMSG_LEN(sizeof(IN_PKTINFO))) {
            IN_PKTINFO packet;
            memcpy(&packet, WSA_CMSG_DATA(field), sizeof packet);
            metadata = tn_udp_encode_packet_info(info, &packet.ipi_addr, 4, packet.ipi_ifindex, n->packet_info_port);
            break;
        }
        if (field->cmsg_level == IPPROTO_IPV6 && field->cmsg_type == IPV6_PKTINFO &&
            field->cmsg_len >= WSA_CMSG_LEN(sizeof(IN6_PKTINFO))) {
            IN6_PKTINFO packet;
            memcpy(&packet, WSA_CMSG_DATA(field), sizeof packet);
            metadata = tn_udp_encode_packet_info(info, &packet.ipi6_addr, 6, packet.ipi6_ifindex, n->packet_info_port);
        }
    }
#else
    union { struct cmsghdr align; unsigned char bytes[128]; } control;
    struct iovec buffer = {data ? data : (uint8_t*)&empty, (size_t)length};
    struct msghdr message = {0};
    message.msg_name = &address; message.msg_namelen = sizeof address;
    message.msg_iov = &buffer; message.msg_iovlen = 1;
    message.msg_control = control.bytes; message.msg_controllen = sizeof control.bytes;
    count = recvmsg(n->s, &message, 0);
    if (count < 0) { *error = tn_net_err(); return -1; }
    if (message.msg_flags & MSG_TRUNC) return -NE_TOOBIG;
    if (message.msg_flags & MSG_CTRUNC) return -NE_STATE;
    for (struct cmsghdr* field = CMSG_FIRSTHDR(&message); field; field = CMSG_NXTHDR(&message, field)) {
        if (field->cmsg_level == IPPROTO_IP && field->cmsg_type == IP_PKTINFO &&
            field->cmsg_len >= CMSG_LEN(sizeof(struct in_pktinfo))) {
            struct in_pktinfo packet;
            memcpy(&packet, CMSG_DATA(field), sizeof packet);
            metadata = tn_udp_encode_packet_info(info, &packet.ipi_addr, 4, (uint32_t)packet.ipi_ifindex, n->packet_info_port);
            break;
        }
        if (field->cmsg_level == IPPROTO_IPV6 && field->cmsg_type == IPV6_PKTINFO &&
            field->cmsg_len >= CMSG_LEN(sizeof(struct in6_pktinfo))) {
            struct in6_pktinfo packet;
            memcpy(&packet, CMSG_DATA(field), sizeof packet);
            metadata = tn_udp_encode_packet_info(info, &packet.ipi6_addr, 6, packet.ipi6_ifindex, n->packet_info_port);
        }
    }
#endif
    if (metadata < 0) return metadata;
    int64_t family = tn_udp_address(&address, from);
    if (family < 0) return family;
    from[18] = (uint8_t)family;
    return count;
#endif
}

static void tn_udp_run(void* p) {
    tn_udp_call* c = (tn_udp_call*)p;
    struct sockaddr_storage ss; int address_len = 0;
    int64_t deadline = tn_net_deadline(c->timeout_ms);
    c->result = tn_net_init(); if (c->result < 0) return;
    if (c->operation == TN_UDP_BIND) {
        int one = 1, error; tn_sock s; tn_net* n;
        int only = (c->bind_flags & TN_BIND_V6_ONLY) != 0;
        int reuse_port = (c->bind_flags & TN_BIND_REUSE_PORT) != 0;
        int fast_open = (c->bind_flags & TN_BIND_FAST_OPEN) != 0;
        if ((c->bind_flags & ~(int64_t)(TN_BIND_V6_ONLY | TN_BIND_REUSE_PORT | TN_BIND_FAST_OPEN)) ||
            (fast_open && (c->type != SOCK_STREAM || c->backlog <= 0 || c->backlog > INT_MAX)) ||
            (c->family != 6 && only) || !tn_net_sockaddr(c->address, c->family, c->port, c->scope, &ss, &address_len)) {
            c->result = -NE_INVALID;
            return;
        }
#if !defined(__linux__) || !defined(SO_REUSEPORT)
        if (reuse_port) { c->result = -NE_UNSUPPORTED; return; }
#endif
#if !defined(TN_NET_FAST_OPEN_WINDOWS) && !(defined(__linux__) && defined(TCP_FASTOPEN))
        if (fast_open) { c->result = -NE_UNSUPPORTED; return; }
#endif
        s = tn_net_socket_protocol(ss.ss_family, c->type, c->protocol);
        if (s == TN_BAD) { c->result = tn_net_fail(tn_net_err()); return; }
#if defined(__linux__) && defined(SO_REUSEPORT)
        if (reuse_port && setsockopt(s, SOL_SOCKET, SO_REUSEPORT, &one, sizeof one) != 0) goto failed;
#endif
#ifdef _WIN32
        if (c->type != SOCK_RAW && setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (const char*)&one, sizeof one) != 0) goto failed;
#else
        if (c->type == SOCK_STREAM && setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one) != 0) goto failed;
#endif
        if (c->type != SOCK_RAW && c->family == 6 && setsockopt(s, IPPROTO_IPV6, IPV6_V6ONLY, (const char*)&only, sizeof only) != 0) goto failed;
#ifdef _WIN32
        if (c->type == SOCK_DGRAM) {
            BOOL reset = FALSE; DWORD bytes;
            if (WSAIoctl(s, SIO_UDP_CONNRESET, &reset, sizeof reset, 0, 0, &bytes, 0, 0) != 0) goto failed;
        }
#endif
#ifdef IP_MULTICAST_ALL
        if (c->type == SOCK_DGRAM && setsockopt(s, IPPROTO_IP, IP_MULTICAST_ALL, &(int){0}, sizeof(int)) != 0) goto failed;
#endif
#ifdef IPV6_MULTICAST_ALL
        if (c->type == SOCK_DGRAM && c->family == 6 &&
            setsockopt(s, IPPROTO_IPV6, IPV6_MULTICAST_ALL, &(int){0}, sizeof(int)) != 0) goto failed;
#endif
        if (bind(s, (struct sockaddr*)&ss, address_len) != 0) goto failed;
#ifdef TN_NET_FAST_OPEN_WINDOWS
        if (fast_open && setsockopt(s, IPPROTO_TCP, TCP_FASTOPEN, (const char*)&one, sizeof one) != 0) goto failed;
#elif defined(__linux__) && defined(TCP_FASTOPEN)
        if (fast_open) {
            int queue = (int)c->backlog;
            if (setsockopt(s, IPPROTO_TCP, TCP_FASTOPEN, &queue, sizeof queue) != 0) goto failed;
        }
#endif
        if (c->type == SOCK_STREAM && listen(s, (int)c->backlog) != 0) goto failed;
        n = tn_net_wrap(s, &c->result); if (n) c->result = (int64_t)(intptr_t)n;
        return;
failed:
        error = tn_net_err(); tn_udp_close_raw(s); c->result = tn_net_fail(error); return;
    }
    if (c->length < 0 || c->length > INT_MAX) { c->result = -NE_TOOBIG; return; }
    tn_net* n = (tn_net*)(intptr_t)c->handle;
    if (c->operation == TN_UDP_SEND) {
        struct sockaddr_storage local;
#ifdef _WIN32
        int size = sizeof local;
#else
        socklen_t size = sizeof local;
#endif
        if (!tn_net_sockaddr(c->address, c->family, c->port, c->scope, &ss, &address_len)) { c->result = -NE_INVALID; return; }
        if (getsockname(n->s, (struct sockaddr*)&local, &size) != 0) { c->result = tn_net_fail(tn_net_err()); return; }
        if (local.ss_family != ss.ss_family) { c->result = -NE_INVALID; return; }
    }
    for (;;) {
        int error, stopped = tn_net_stopped(deadline, c->token); int64_t count; uint8_t empty;
        if (stopped) { c->result = -stopped; return; }
        if (c->info) {
            error = 0;
            count = tn_udp_recv_packet_once(n, c->buffer, (int)c->length, c->from, c->info, &error);
            if (!error) { c->result = count; return; }
        } else if (c->operation == TN_UDP_SEND) {
            count = sendto(n->s, c->data ? (const char*)c->data : (const char*)&empty, (int)c->length, 0, (struct sockaddr*)&ss, address_len);
            if (count >= 0) { c->result = count == c->length ? count : -NE_TOOBIG; return; }
        } else {
#ifdef _WIN32
            int size = sizeof ss;
            count = recvfrom(n->s, c->buffer ? (char*)c->buffer : (char*)&empty, (int)c->length, 0, (struct sockaddr*)&ss, &size);
#else
            struct iovec io; struct msghdr message;
            memset(&message, 0, sizeof message);
            io.iov_base = c->buffer ? c->buffer : &empty; io.iov_len = (size_t)c->length;
            message.msg_name = &ss; message.msg_namelen = sizeof ss; message.msg_iov = &io; message.msg_iovlen = 1;
            count = recvmsg(n->s, &message, 0);
            if (count >= 0 && (message.msg_flags & MSG_TRUNC)) { c->result = -NE_TOOBIG; return; }
#endif
            if (count >= 0) {
                int64_t family = tn_udp_address(&ss, c->from);
                if (family < 0) { c->result = family; return; }
                // family is returned in two reserved address-record bytes, not a struct across the ABI.
                c->from[18] = (uint8_t)family; c->result = count; return;
            }
        }
        if (!c->info) error = tn_net_err();
#ifdef _WIN32
        if (error == WSAEINTR) continue;
#else
        if (error == EINTR) continue;
#endif
        if (error != TN_WOULD) { c->result = tn_net_fail(error); return; }
        stopped = tn_net_wait(n, c->operation == TN_UDP_SEND ? TN_WR : TN_RD, deadline, c->token);
        if (stopped) { c->result = -stopped; return; }
    }
}
static int64_t tn_udp_do(tn_udp_call* c) { tn_gc_blocking_call(tn_udp_run, c); return c->result; }
int64_t tn_net_listen_options(const uint8_t* a, int64_t f, int64_t port, int64_t scope, int64_t backlog, int64_t flags) {
    tn_udp_call c; memset(&c, 0, sizeof c); c.operation = TN_UDP_BIND; c.type = SOCK_STREAM; c.address = a; c.family = f; c.port = port; c.scope = scope; c.backlog = backlog; c.bind_flags = flags; return tn_udp_do(&c);
}
int64_t tn_net_udp_bind(const uint8_t* a, int64_t f, int64_t port, int64_t scope, int64_t flags) {
    tn_udp_call c; memset(&c, 0, sizeof c); c.operation = TN_UDP_BIND; c.type = SOCK_DGRAM; c.address = a; c.family = f; c.port = port; c.scope = scope; c.bind_flags = flags; return tn_udp_do(&c);
}
int64_t tn_net_udp_associate(int64_t handle, const uint8_t* address, int64_t family, int64_t port, int64_t scope) {
    struct sockaddr_storage peer;
    int length;
    if (!handle || port < 1 || port > 65535 || !tn_net_sockaddr(address, family, port, scope, &peer, &length))
        return -NE_INVALID;
    tn_net* n = (tn_net*)(intptr_t)handle;
    for (;;) {
        if (connect(n->s, (struct sockaddr*)&peer, length) == 0) return 0;
        int error = tn_net_err();
        if (error != TN_INTR) return tn_net_fail(error);
    }
}
int64_t tn_net_raw_bind(const uint8_t* a, int64_t f, int64_t scope, int64_t protocol) {
    if (protocol < 1 || protocol > 254) return -NE_INVALID;
    tn_udp_call c = {0};
    c.operation = TN_UDP_BIND; c.type = SOCK_RAW; c.protocol = (int)protocol;
    c.address = a; c.family = f; c.scope = scope;
    return tn_udp_do(&c);
}
int64_t tn_net_udp_send(int64_t h, const uint8_t* data, int64_t length, const uint8_t* a, int64_t f, int64_t port, int64_t scope, int64_t ms, int64_t token) {
    tn_udp_call c; memset(&c, 0, sizeof c); c.operation = TN_UDP_SEND; c.handle = h; c.data = data; c.length = length; c.address = a; c.family = f; c.port = port; c.scope = scope; c.timeout_ms = ms; c.token = token; return tn_udp_do(&c);
}
int64_t tn_net_udp_recv(int64_t h, uint8_t* data, int64_t length, uint8_t* from, int64_t ms, int64_t token) {
    tn_udp_call c; memset(&c, 0, sizeof c); c.operation = TN_UDP_RECV; c.handle = h; c.buffer = data; c.length = length; c.from = from; c.timeout_ms = ms; c.token = token; return tn_udp_do(&c);
}
/* Fields 2 through 4 are shared by queries and multicast setters. */
static int tn_multicast_option(int64_t family, int64_t field) {
    static const int v4[] = {IP_MULTICAST_IF, IP_MULTICAST_LOOP, IP_MULTICAST_TTL};
    static const int v6[] = {IPV6_MULTICAST_IF, IPV6_MULTICAST_LOOP, IPV6_MULTICAST_HOPS};
    return (family == 4 ? v4 : v6)[field - 2];
}

int64_t tn_net_udp_recv_packet(int64_t h, uint8_t* data, int64_t length, uint8_t* from, uint8_t* info, int64_t ms, int64_t token) {
    if (!h || !from || !info) return -NE_INVALID;
    tn_udp_call c = {0};
    c.operation = TN_UDP_RECV; c.handle = h; c.buffer = data; c.length = length;
    c.from = from; c.info = info; c.timeout_ms = ms; c.token = token;
    return tn_udp_do(&c);
}

int64_t tn_net_udp_multicast_get(int64_t handle, int64_t family, int64_t field) {
    if (!handle || (family != 4 && family != 6) || field < 2 || field > 4) return -NE_INVALID;
    tn_net* n = (tn_net*)(intptr_t)handle;
    uint32_t value = 0;
#ifdef _WIN32
    int size = sizeof value;
#else
    socklen_t size = sizeof value;
#endif
    int level = family == 4 ? IPPROTO_IP : IPPROTO_IPV6;
    if (getsockopt(n->s, level, tn_multicast_option(family, field), (char*)&value, &size) != 0)
        return tn_net_fail(tn_net_err());
    if (field == 2) {
        if (size != sizeof value) return -NE_STATE;
        if (family == 4 && value != 0) {
            value = ntohl(value);
#ifdef _WIN32
            /* Winsock returns the selected IPv4 address or the encoded 0/8 index. */
            if ((value >> 24) == 0) return value;
#endif
            return (INT64_C(1) << 32) | value;
        }
        return value;
    }
    if (size == 1) return *(const unsigned char*)&value;
    if (size != sizeof value) return -NE_STATE;
    return value;
}

int64_t tn_net_udp_multicast(int64_t h, int64_t family, int64_t operation,
                             const uint8_t* group, const uint8_t* iface, int64_t value) {
    tn_net* n = (tn_net*)(intptr_t)h;
    if (family != 4 && family != 6) return -NE_INVALID;
    int level = family == 4 ? IPPROTO_IP : IPPROTO_IPV6;
    int result;
    switch (operation) {
    case 0: case 1:
        if (family == 4) {
            if (!group || !iface || (group[0] & 0xf0) != 0xe0) return -NE_INVALID;
            struct ip_mreq request;
            memset(&request, 0, sizeof request);
            memcpy(&request.imr_multiaddr, group, 4);
            memcpy(&request.imr_interface, iface, 4);
            result = setsockopt(n->s, level, operation == 0 ? IP_ADD_MEMBERSHIP : IP_DROP_MEMBERSHIP,
                                (const char*)&request, sizeof request);
        } else {
            if (!group || group[0] != 0xff || value < 0 || value > UINT32_MAX) return -NE_INVALID;
            struct ipv6_mreq request;
            memset(&request, 0, sizeof request);
            memcpy(&request.ipv6mr_multiaddr, group, 16);
            request.ipv6mr_interface = (uint32_t)value;
            result = setsockopt(n->s, level, operation == 0 ? IPV6_JOIN_GROUP : IPV6_LEAVE_GROUP,
                                (const char*)&request, sizeof request);
        }
        break;
    case 2:
        if (family == 4) {
            if (!iface) return -NE_INVALID;
            struct in_addr address;
            memcpy(&address, iface, 4);
            result = setsockopt(n->s, level, tn_multicast_option(family, operation), (const char*)&address, sizeof address);
        } else {
            if (value < 0 || value > UINT32_MAX) return -NE_INVALID;
            uint32_t index = (uint32_t)value;
            result = setsockopt(n->s, level, tn_multicast_option(family, operation), (const char*)&index, sizeof index);
        }
        break;
    case 3: case 4: {
        if (value < 0 || value > (operation == 3 ? 1 : 255)) return -NE_INVALID;
        int setting = (int)value;
        int option = tn_multicast_option(family, operation);
        if (family == 4) {
#ifdef _WIN32
            result = setsockopt(n->s, level, option, (const char*)&setting, sizeof setting);
#else
            unsigned char byte = (unsigned char)setting;
            result = setsockopt(n->s, level, option, &byte, sizeof byte);
#endif
        } else {
            result = setsockopt(n->s, level, option, (const char*)&setting, sizeof setting);
        }
        break;
    }
    default:
        return -NE_INVALID;
    }
    return result == 0 ? 0 : tn_net_fail(tn_net_err());
}

int64_t tn_net_udp_multicast_source(int64_t handle, int64_t family, int64_t operation,
                                    const uint8_t* group, const uint8_t* source,
                                    const uint8_t* iface, int64_t index) {
    if (!handle || !group || !source || (operation != 0 && operation != 1)) return -NE_INVALID;
    tn_net* n = (tn_net*)(intptr_t)handle;
    int result;
    if (family == 4) {
        if (!iface || (group[0] & 0xf0) != 0xe0) return -NE_INVALID;
#if defined(IP_ADD_SOURCE_MEMBERSHIP) && defined(IP_DROP_SOURCE_MEMBERSHIP)
        struct ip_mreq_source request = {0};
        memcpy(&request.imr_multiaddr, group, 4);
        memcpy(&request.imr_sourceaddr, source, 4);
        memcpy(&request.imr_interface, iface, 4);
        int option = operation == 0 ? IP_ADD_SOURCE_MEMBERSHIP : IP_DROP_SOURCE_MEMBERSHIP;
        result = setsockopt(n->s, IPPROTO_IP, option, (const char*)&request, sizeof request);
#else
        return -NE_UNSUPPORTED;
#endif
    } else if (family == 6) {
        if (group[0] != 0xff || index < 0 || index > UINT32_MAX) return -NE_INVALID;
#if defined(MCAST_JOIN_SOURCE_GROUP) && defined(MCAST_LEAVE_SOURCE_GROUP)
        struct group_source_req request = {0};
        int length;
        request.gsr_interface = (uint32_t)index;
        tn_net_sockaddr(group, 6, 0, 0, &request.gsr_group, &length);
        tn_net_sockaddr(source, 6, 0, 0, &request.gsr_source, &length);
        int option = operation == 0 ? MCAST_JOIN_SOURCE_GROUP : MCAST_LEAVE_SOURCE_GROUP;
        result = setsockopt(n->s, IPPROTO_IPV6, option, (const char*)&request, sizeof request);
#else
        return -NE_UNSUPPORTED;
#endif
    } else {
        return -NE_INVALID;
    }
    return result == 0 ? 0 : tn_net_fail(tn_net_err());
}

/* Stable IDs shared with the typed std.net wrappers. */
typedef struct tn_net_int_option { int level, name, minimum, maximum; } tn_net_int_option;
static const tn_net_int_option tn_net_socket_options[] = {
    {IPPROTO_TCP, TCP_NODELAY, 0, 1},
    {SOL_SOCKET, SO_KEEPALIVE, 0, 1},
    {SOL_SOCKET, SO_SNDBUF, 1, INT_MAX},
    {SOL_SOCKET, SO_RCVBUF, 1, INT_MAX},
    {SOL_SOCKET, SO_BROADCAST, 0, 1},
    {IPPROTO_IP, IP_TTL, 1, 255},
    {IPPROTO_IPV6, IPV6_UNICAST_HOPS, 1, 255},
#ifdef _WIN32
    {IPPROTO_IP, -1, 0, 255},
    {IPPROTO_IPV6, -1, 0, 255},
#else
    {IPPROTO_IP, IP_TOS, 0, 255},
    {IPPROTO_IPV6, IPV6_TCLASS, 0, 255},
#endif
#ifdef TCP_KEEPIDLE
    {IPPROTO_TCP, TCP_KEEPIDLE, 1, INT_MAX},
#else
    {IPPROTO_TCP, -1, 1, INT_MAX},
#endif
#ifdef TCP_KEEPINTVL
    {IPPROTO_TCP, TCP_KEEPINTVL, 1, INT_MAX},
#else
    {IPPROTO_TCP, -1, 1, INT_MAX},
#endif
#ifdef TCP_KEEPCNT
    {IPPROTO_TCP, TCP_KEEPCNT, 1, INT_MAX},
#else
    {IPPROTO_TCP, -1, 1, INT_MAX},
#endif
#if defined(__linux__) && defined(TCP_USER_TIMEOUT)
    {IPPROTO_TCP, TCP_USER_TIMEOUT, 0, INT_MAX},
#else
    {IPPROTO_TCP, -1, 0, INT_MAX},
#endif
#if defined(__linux__) && defined(TCP_CORK)
    {IPPROTO_TCP, TCP_CORK, 0, 1},
#else
    {IPPROTO_TCP, -1, 0, 1},
#endif
#if defined(__linux__) && defined(TCP_QUICKACK)
    {IPPROTO_TCP, TCP_QUICKACK, 0, 1},
#else
    {IPPROTO_TCP, -1, 0, 1},
#endif
};

static const tn_net_int_option* tn_net_find_option(int64_t option) {
    if (option < 0 || option >= (int64_t)(sizeof tn_net_socket_options / sizeof tn_net_socket_options[0])) return NULL;
    return &tn_net_socket_options[option];
}

int64_t tn_net_set_option(int64_t h, int64_t option, int64_t value) {
    const tn_net_int_option* spec = tn_net_find_option(option);
    if (!spec) return -NE_INVALID;
    if (spec->name < 0) return -NE_UNSUPPORTED;
    if (spec->maximum == 1) value = value != 0;
    if (value < spec->minimum || value > spec->maximum) return -NE_INVALID;
    int setting = (int)value;
    tn_net* n = (tn_net*)(intptr_t)h;
    if (setsockopt(n->s, spec->level, spec->name, (const char*)&setting, sizeof setting) != 0)
        return tn_net_fail(tn_net_err());
    return 0;
}

int64_t tn_net_get_option(int64_t h, int64_t option) {
    const tn_net_int_option* spec = tn_net_find_option(option);
    if (!spec) return -NE_INVALID;
    if (spec->name < 0) return -NE_UNSUPPORTED;
    tn_net* n = (tn_net*)(intptr_t)h;
    int value = 0;
#ifdef _WIN32
    int length = sizeof value;
#else
    socklen_t length = sizeof value;
#endif
    if (getsockopt(n->s, spec->level, spec->name, (char*)&value, &length) != 0)
        return tn_net_fail(tn_net_err());
    return value;
}
