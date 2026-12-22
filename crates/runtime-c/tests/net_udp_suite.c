/* Separate from NET_RUNTIME: only this test inspects its first native socket field. */
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
typedef SOCKET native_socket;
typedef int native_len;
#define native_close closesocket
#else
#include <sys/socket.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <net/if.h>
#include <arpa/inet.h>
#include <unistd.h>
typedef int native_socket;
typedef socklen_t native_len;
#define native_close close
#endif

int64_t tn_net_udp_bind(const uint8_t*, int64_t, int64_t, int64_t, int64_t);
int64_t tn_net_udp_associate(int64_t, const uint8_t*, int64_t, int64_t, int64_t);
int64_t tn_net_udp_send(int64_t, const uint8_t*, int64_t, const uint8_t*, int64_t, int64_t, int64_t, int64_t, int64_t);
int64_t tn_net_udp_multicast_source(int64_t, int64_t, int64_t, const uint8_t*, const uint8_t*, const uint8_t*, int64_t);
int64_t tn_net_udp_multicast_get(int64_t, int64_t, int64_t);
int64_t tn_net_udp_multicast(int64_t, int64_t, int64_t, const uint8_t*, const uint8_t*, int64_t);
int64_t tn_net_udp_enable_packet_info(int64_t);
int64_t tn_net_udp_recv_packet(int64_t, uint8_t*, int64_t, uint8_t*, uint8_t*, int64_t, int64_t);
int64_t tn_net_udp_recv(int64_t, uint8_t*, int64_t, uint8_t*, int64_t, int64_t);
int64_t tn_net_listen_options(const uint8_t*, int64_t, int64_t, int64_t, int64_t, int64_t);
int64_t tn_net_connect(const uint8_t*, int64_t, int64_t, int64_t, int64_t, int64_t);
int64_t tn_net_connect_fast_open(const uint8_t*, int64_t, int64_t, int64_t, const uint8_t*, int64_t, int64_t, int64_t, int64_t*);
int64_t tn_net_read(int64_t, uint8_t*, int64_t, int64_t, int64_t);
int64_t tn_net_write(int64_t, const uint8_t*, int64_t, int64_t, int64_t);
int64_t tn_net_accept(int64_t, int64_t, int64_t);
int64_t tn_net_set_option(int64_t, int64_t, int64_t);
int64_t tn_net_addr(int64_t, int64_t, uint8_t*);
int64_t tn_net_close(int64_t);
static const uint8_t lo4[16] = {127, 0, 0, 1};
static const uint8_t lo6[16] = {0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1};
static const uint8_t any6[16] = {0};
static int failures;
#define CHECK(c, ...) do { if (!(c)) { printf("FAIL line %d: ", __LINE__); printf(__VA_ARGS__); puts(""); failures++; } } while (0)
static void drop(int64_t h) { if (h >= 0) CHECK(tn_net_close(h) == 0, "close handle"); }
static int port(int64_t h) {
    uint8_t a[24] = {0};
    int64_t f = tn_net_addr(h, 0, a);
    CHECK(f == 4 || f == 6, "local address family: %lld", (long long)f);
    CHECK(a[16] || a[17], "ephemeral port assigned");
    return a[16] | (a[17] << 8);
}
static int64_t send_to(int64_t h, const char* data, int len, int p) {
    return tn_net_udp_send(h, (const uint8_t*)data, len, lo4, 4, p, 0, 1000, 0);
}
/* Probe native IPv6 independently so a bridge failure cannot become a skip. */
static int ipv6_available(void) {
    native_socket s = socket(AF_INET6, SOCK_DGRAM, 0);
    struct sockaddr_in6 a; int result;
#ifdef _WIN32
    if (s == INVALID_SOCKET) return 0;
#else
    if (s < 0) return 0;
#endif
    memset(&a, 0, sizeof a); a.sin6_family = AF_INET6; a.sin6_addr = in6addr_loopback;
    result = bind(s, (struct sockaddr*)&a, sizeof a);
    native_close(s);
    printf("native_ipv6=%s\n", result == 0 ? "available" : "unavailable");
    return result == 0;
}
static void echo(int family) {
    const uint8_t* lo = family == 4 ? lo4 : lo6;
    int64_t server = tn_net_udp_bind(lo, family, 0, 0, 0), client = tn_net_udp_bind(lo, family, 0, 0, 0);
    uint8_t b[32] = {0}, from[24] = {0}, local[24] = {0}; int sp, cp;
    CHECK(server >= 0 && client >= 0, "IPv%d bind: %lld,%lld", family, (long long)server, (long long)client);
    if (server < 0 || client < 0) { drop(server); drop(client); return; }
    sp = port(server); cp = port(client);
    CHECK(tn_net_addr(server, 0, local) == family && memcmp(local, lo, 16) == 0, "bound endpoint bytes");
    CHECK(tn_net_udp_send(client, (const uint8_t*)"udp", 3, lo, family, sp, 0, 1000, 0) == 3, "echo send");
    CHECK(tn_net_udp_recv(server, b, sizeof b, from, 1000, 0) == 3 && memcmp(b, "udp", 3) == 0, "echo receive");
    CHECK(from[18] == family && from[19] == 0 && memcmp(from, lo, 16) == 0 && (from[16] | (from[17] << 8)) == cp, "source endpoint record");
    CHECK(from[20] == 0 && from[21] == 0 && from[22] == 0 && from[23] == 0, "loopback scope zero");
    CHECK(tn_net_udp_send(server, b, 3, from, from[18], cp, 0, 1000, 0) == 3, "reply using source address");
    memset(from, 0, sizeof from); memset(b, 0, sizeof b);
    CHECK(tn_net_udp_recv(client, b, sizeof b, from, 1000, 0) == 3 && memcmp(b, "udp", 3) == 0 && from[18] == family && (from[16] | (from[17] << 8)) == sp, "echo reply endpoint");
    drop(client); drop(server); printf("echo%d=ok\n", family);
}
static void connected(int family) {
    const uint8_t* lo = family == 4 ? lo4 : lo6;
    int64_t client = tn_net_udp_bind(lo, family, 0, 0, 0);
    int64_t peer = tn_net_udp_bind(lo, family, 0, 0, 0);
    int64_t stranger = tn_net_udp_bind(lo, family, 0, 0, 0);
    CHECK(client >= 0 && peer >= 0 && stranger >= 0, "connected UDP setup");
    if (client >= 0 && peer >= 0 && stranger >= 0) {
        uint8_t buf[4], from[24];
        int peer_port = port(peer), client_port = port(client);
        CHECK(tn_net_udp_associate(client, lo, family, peer_port, 0) == 0, "associate UDP peer");
        CHECK(tn_net_addr(client, 1, from) == family &&
              (from[16] | from[17] << 8) == peer_port, "peer recorded by kernel");
        CHECK(tn_net_udp_send(stranger, (const uint8_t*)"x", 1, lo, family, client_port, 0, 1000, 0) == 1,
              "send from a different source address/port");
        CHECK(tn_net_udp_recv(client, buf, sizeof buf, from, 50, 0) == -9, "kernel filters other senders");
        CHECK(tn_net_udp_send(peer, (const uint8_t*)"a", 1, lo, family, client_port, 0, 1000, 0) == 1,
              "send from the authorized peer");
        CHECK(tn_net_udp_recv(client, buf, sizeof buf, from, 1000, 0) == 1 && buf[0] == 'a',
              "connected datagram is received intact");
        CHECK(tn_net_udp_send(client, buf, 1, lo, family, peer_port, 0, 1000, 0) == 1 &&
              tn_net_udp_recv(peer, buf, sizeof buf, from, 1000, 0) == 1, "connected datagram round trip");
    }
    drop(stranger); drop(peer); drop(client);
}
static int64_t bind_for_port_test(int tcp, const uint8_t* address, int family, int p, int flags) {
    if (tcp) return tn_net_listen_options(address, family, p, 0, 4, flags);
    return tn_net_udp_bind(address, family, p, 0, flags);
}

static void reuse_port(int family, int tcp) {
    const uint8_t* addr = family == 4 ? lo4 : lo6;
    const int exclusive = family == 6 ? 1 : 0, reuse = exclusive | 2;
    int64_t first = bind_for_port_test(tcp, addr, family, 0, reuse);
#if defined(__linux__) && defined(SO_REUSEPORT)
    CHECK(first >= 0, "first shared bind TCP=%d IPv%d", tcp, family);
    if (first >= 0) {
        int p = port(first);
        int64_t second = bind_for_port_test(tcp, addr, family, p, reuse);
        int64_t exclusive_conflict = bind_for_port_test(tcp, addr, family, p, exclusive);
        CHECK(second >= 0, "second shared bind TCP=%d IPv%d", tcp, family);
        CHECK(exclusive_conflict == -3, "ordinary bind cannot join a shared port TCP=%d IPv%d", tcp, family);
        int64_t client = tcp ? tn_net_connect(addr, family, p, 0, 1000, 0) :
                               tn_net_udp_bind(addr, family, 0, 0, exclusive);
        CHECK(client >= 0, "open client for shared port");
        if (client >= 0 && second >= 0 && tcp) {
            int64_t accepted = tn_net_accept(first, 50, 0);
            if (accepted == -9) accepted = tn_net_accept(second, 1000, 0);
            CHECK(accepted >= 0, "one shared TCP listener accepts");
            drop(accepted);
        } else if (client >= 0 && second >= 0) {
            uint8_t data[1], from[24];
            CHECK(tn_net_udp_send(client, (const uint8_t*)"s", 1, addr, family, p, 0, 1000, 0) == 1,
                  "send to shared UDP port");
            int64_t received = tn_net_udp_recv(first, data, sizeof data, from, 50, 0);
            if (received == -9) received = tn_net_udp_recv(second, data, sizeof data, from, 1000, 0);
            CHECK(received == 1 && data[0] == 's', "one shared UDP socket receives");
        }
        drop(client);
        drop(exclusive_conflict);
        drop(second);
    }
#else
    CHECK(first == -15, "shared bind is unsupported TCP=%d IPv%d", tcp, family);
#endif
    drop(first);
    first = bind_for_port_test(tcp, addr, family, 0, exclusive);
    CHECK(first >= 0, "ordinary bind succeeds after shared-port test");
    if (first >= 0) {
        int64_t conflict = bind_for_port_test(tcp, addr, family, port(first), reuse);
#if defined(__linux__) && defined(SO_REUSEPORT)
        CHECK(conflict == -3, "shared bind cannot join an ordinary port TCP=%d IPv%d", tcp, family);
#else
        CHECK(conflict == -15, "shared bind remains unsupported");
#endif
        drop(conflict);
    }
    drop(first);
}

static void packet_info(int listener_family, int sender_family, int v6_only) {
    const uint8_t* destination = sender_family == 4 ? lo4 : lo6;
    const uint8_t any[16] = {0};
    int64_t listener = tn_net_udp_bind(any, listener_family, 0, 0, v6_only);
    int64_t sender = tn_net_udp_bind(destination, sender_family, 0, 0, 0);
    CHECK(listener >= 0 && sender >= 0, "packet-info endpoints");
    if (listener >= 0 && sender >= 0) {
        const int p = port(listener);
        uint8_t from[24], info[24], buffer[1];
        CHECK(tn_net_udp_recv_packet(listener, buffer, sizeof buffer, from, info, 100, 0) == -2,
              "packet information must be enabled");
        CHECK(tn_net_udp_enable_packet_info(listener) == 0 && tn_net_udp_enable_packet_info(listener) == 0,
              "idempotent packet-info setup");
        CHECK(tn_net_udp_send(sender, (const uint8_t*)"hi", 2, destination, sender_family, p, 0, 1000, 0) == 2,
              "send truncated datagram");
        CHECK(tn_net_udp_recv_packet(listener, buffer, sizeof buffer, from, info, 1000, 0) == -14,
              "packet-info receive preserves truncation semantics");
        CHECK(tn_net_udp_send(sender, NULL, 0, destination, sender_family, p, 0, 1000, 0) == 0,
              "send empty datagram");
        CHECK(tn_net_udp_recv_packet(listener, NULL, 0, from, info, 1000, 0) == 0,
              "receive metadata on empty datagram in zero-capacity buffer");
        CHECK(from[18] == listener_family && (from[16] | from[17] << 8) == port(sender), "packet-info source record");
        CHECK(info[18] == sender_family && (info[16] | info[17] << 8) == p &&
              memcmp(info, destination, 16) == 0, "packet-info destination record");
        CHECK(info[20] || info[21] || info[22] || info[23], "ingress interface index");
        CHECK(tn_net_udp_send(sender, (const uint8_t*)"x", 1, destination, sender_family, p, 0, 1000, 0) == 1 &&
              tn_net_udp_recv(listener, buffer, sizeof buffer, from, 1000, 0) == 1 && buffer[0] == 'x',
              "ordinary receive works after enabling packet information");
    }
    drop(listener); drop(sender);
}
static void fast_open(int family, int expect_syn_data) {
    const uint8_t* address = family == 4 ? lo4 : lo6;
    int64_t configured = tn_net_listen_options(address, family, 0, 0, 4, 4);
    int64_t accepted = -1;
    const uint8_t payload = 42;
#if defined(TCP_FASTOPEN) && (defined(_WIN32) || (defined(__linux__) && defined(MSG_FASTOPEN)))
    CHECK(configured >= 0, "Fast Open listener IPv%d", family);
    if (configured >= 0) {
        native_socket s; memcpy(&s, (void*)(intptr_t)configured, sizeof s);
        int queue = 0; native_len size = sizeof queue;
#ifdef _WIN32
        const int expected_option = 1;
#else
        const int expected_option = 4;
#endif
        CHECK(getsockopt(s, IPPROTO_TCP, TCP_FASTOPEN, (char*)&queue, &size) == 0 && queue == expected_option,
              "kernel receives the Fast Open setting");
        int p = port(configured);
        int64_t client = tn_net_connect_fast_open(address, family, p, 0, &payload, 1, 1000, 0, &accepted);
        CHECK(client >= 0 && (accepted == 0 || accepted == 1), "connect and report the accepted prefix IPv%d", family);
#ifdef _WIN32
        (void)expect_syn_data;
        CHECK(accepted == 1, "ConnectEx reports the entire submitted prefix");
#else
        if (expect_syn_data >= 0 && family == 4)
            CHECK(accepted == expect_syn_data, "expected Fast Open prefix %d, got %lld", expect_syn_data, (long long)accepted);
#endif
        if (client >= 0) {
            if (accepted == 0) CHECK(tn_net_write(client, &payload, 1, 1000, 0) == 1, "send remaining bytes after fallback");
            int64_t peer = tn_net_accept(configured, 1000, 0);
            CHECK(peer >= 0, "accept the Fast Open client");
            if (peer >= 0) {
                uint8_t received;
                CHECK(tn_net_read(peer, &received, 1, 1000, 0) == 1 && received == payload, "initial byte reaches the peer");
                CHECK(tn_net_read(peer, &received, 1, 50, 0) == -9, "no duplicate initial byte");
            }
            drop(peer); drop(client);
        }
    }
#else
    (void)expect_syn_data;
    CHECK(configured == -15, "Fast Open listener unsupported");
    CHECK(tn_net_connect_fast_open(address, family, 1, 0, &payload, 1, 1000, 0, &accepted) == -15,
          "Fast Open client unsupported");
#endif
    CHECK(tn_net_connect_fast_open(address, family, 1, 0, &payload, 1, 0, 0, &accepted) == -9,
          "expired Fast Open call takes precedence over provider setup");
    drop(configured);
}
static void validation(void) {
    int64_t a = tn_net_udp_bind(lo4, 4, 0, 0, 0), b; uint8_t buf[4], from[24];
    CHECK(a >= 0, "bind validation socket"); if (a < 0) return;
    b = tn_net_udp_bind(lo4, 4, port(a), 0, 0);
    CHECK(b == -3, "exclusive second bind: %lld", (long long)b); drop(b);
    b = tn_net_udp_bind(lo4, 4, 0, 0, 1); CHECK(b == -1, "IPv4 v6-only is invalid"); drop(b);
    b = tn_net_listen_options(lo4, 4, 0, 0, 8, 1); CHECK(b == -1, "IPv4 TCP v6-only is invalid"); drop(b);
    CHECK(tn_net_udp_send(a, (const uint8_t*)"x", 1, lo6, 6, port(a), 0, 1000, 0) == -1, "IPv4 socket rejects IPv6 destination");
    if (ipv6_available()) {
        b = tn_net_udp_bind(lo6, 6, 0, 0, 0); CHECK(b >= 0, "bind IPv6 validation");
        if (b >= 0) CHECK(tn_net_udp_send(b, (const uint8_t*)"x", 1, lo4, 4, port(a), 0, 1000, 0) == -1, "IPv6 socket rejects plain IPv4 destination");
        drop(b);
    }
    CHECK(tn_net_udp_recv(a, buf, sizeof buf, from, 30, 0) == -9, "invalid sends queue nothing");
    drop(a); puts("validation=ok");
}
static void datagrams(void) {
    int64_t a = tn_net_udp_bind(lo4, 4, 0, 0, 0), b = tn_net_udp_bind(lo4, 4, 0, 0, 0);
    uint8_t buf[8], from[24]; int p;
    CHECK(a >= 0 && b >= 0, "datagram pair"); if (a < 0 || b < 0) { drop(a); drop(b); return; }
    p = port(b);
    CHECK(send_to(a, "", 0, p) == 0, "empty send");
    CHECK(tn_net_udp_recv(b, buf, sizeof buf, from, 1000, 0) == 0 && from[18] == 4, "empty message is a receive with source");
    CHECK(send_to(a, "", 0, p) == 0, "empty send for zero capacity");
    CHECK(tn_net_udp_recv(b, NULL, 0, from, 1000, 0) == 0 && from[18] == 4, "zero capacity accepts empty message");
    CHECK(send_to(a, "large", 5, p) == 5 && send_to(a, "z", 1, p) == 1, "queue truncated message and marker");
    CHECK(tn_net_udp_recv(b, buf, 2, from, 1000, 0) == -14, "truncation is MessageTooLarge");
    CHECK(tn_net_udp_recv(b, buf, sizeof buf, from, 1000, 0) == 1 && buf[0] == 'z', "truncated message consumed exactly once");
    CHECK(send_to(a, "x", 1, p) == 1 && send_to(a, "q", 1, p) == 1, "queue zero-cap truncation and marker");
    CHECK(tn_net_udp_recv(b, NULL, 0, from, 1000, 0) == -14, "nonempty zero-capacity receive truncates");
    CHECK(tn_net_udp_recv(b, buf, sizeof buf, from, 1000, 0) == 1 && buf[0] == 'q', "zero-capacity truncation consumed");
    CHECK(tn_net_udp_recv(b, buf, sizeof buf, from, 30, 0) == -9, "no datagram tails remain");
    drop(a); drop(b); puts("datagrams=ok");
}
static void stopped(void) {
    int64_t a = tn_net_udp_bind(lo4, 4, 0, 0, 0), b = tn_net_udp_bind(lo4, 4, 0, 0, 0), token; int kind, mode, p;
    uint8_t buf[8], from[24];
    CHECK(a >= 0 && b >= 0, "stopped pair"); if (a < 0 || b < 0) { drop(a); drop(b); return; } p = port(b);
    for (kind = 0; kind < 2; kind++) {
        token = tn_cancel_new(kind); CHECK(token != 0, "create token"); tn_cancel_signal(token);
        for (mode = 0; mode < 2; mode++) {
            int64_t ms = mode ? 1000 : 0, tok = mode ? token : 0, expected = mode ? -10 : -9;
            CHECK(send_to(a, "r", 1, p) == 1, "queue stopped receive");
            CHECK(tn_net_udp_recv(b, buf, sizeof buf, from, ms, tok) == expected, "stopped receive kind=%d mode=%d", kind, mode);
            CHECK(tn_net_udp_recv(b, buf, sizeof buf, from, 1000, 0) == 1 && buf[0] == 'r', "stopped receive preserves queued message");
            CHECK(tn_net_udp_send(a, (const uint8_t*)"s", 1, lo4, 4, p, 0, ms, tok) == expected, "stopped send");
            CHECK(tn_net_udp_recv(b, buf, sizeof buf, from, 30, 0) == -9, "stopped send queues nothing");
            CHECK(send_to(a, "u", 1, p) == 1 && tn_net_udp_recv(b, buf, sizeof buf, from, 1000, 0) == 1 && buf[0] == 'u', "socket reusable after stop");
        }
        tn_cancel_release(token);
    }
    drop(a); drop(b); puts("stopped=ok");
}
static void dual(void) {
    int only;
    if (!ipv6_available()) return;
    for (only = 0; only < 2; only++) {
        int64_t u = tn_net_udp_bind(any6, 6, 0, 0, only), a = tn_net_udp_bind(lo4, 4, 0, 0, 0), l, c, peer;
        uint8_t buf[8], from[24]; int p;
        CHECK(u >= 0 && a >= 0, "dual UDP pair only=%d", only);
        if (u >= 0 && a >= 0) {
            uint8_t mapped[16] = {0,0,0,0,0,0,0,0,0,0,255,255,127,0,0,1};
            p = port(u); CHECK(send_to(a, "v", 1, p) == 1, "IPv4 to IPv6 wildcard");
            if (only) CHECK(tn_net_udp_recv(u, buf, sizeof buf, from, 50, 0) == -9, "v6-only UDP rejects IPv4");
            else {
                CHECK(tn_net_udp_recv(u, buf, sizeof buf, from, 1000, 0) == 1 && buf[0] == 'v' && from[18] == 6 && memcmp(from, mapped, 16) == 0, "default dual UDP receives mapped IPv4");
                CHECK(tn_net_udp_send(u, (const uint8_t*)"m", 1, mapped, 6, port(a), 0, 1000, 0) == 1, "mapped IPv6 reply send");
                CHECK(tn_net_udp_recv(a, buf, sizeof buf, from, 1000, 0) == 1 && buf[0] == 'm' && from[18] == 4, "mapped reply reaches IPv4");
            }
            CHECK(tn_net_udp_send(u, (const uint8_t*)"6", 1, lo6, 6, p, 0, 1000, 0) == 1, "native IPv6 remains usable");
            CHECK(tn_net_udp_recv(u, buf, sizeof buf, from, 1000, 0) == 1 && buf[0] == '6' && from[18] == 6, "IPv6 message received");
        }
        drop(a); drop(u);
        l = tn_net_listen_options(any6, 6, 0, 0, 8, only); CHECK(l >= 0, "IPv6 TCP listener only=%d", only);
        if (l < 0) continue;
        c = tn_net_connect(lo4, 4, port(l), 0, 3000, 0);
        if (only) { CHECK(c == -5, "v6-only TCP refuses IPv4: %lld", (long long)c); CHECK(tn_net_accept(l, 30, 0) == -9, "no IPv4 connection queued"); }
        else { CHECK(c >= 0, "dual TCP accepts IPv4"); peer = tn_net_accept(l, 1000, 0); CHECK(peer >= 0, "dual accept"); drop(peer); }
        drop(c); c = tn_net_connect(lo6, 6, port(l), 0, 1000, 0); CHECK(c >= 0, "native IPv6 TCP connect");
        peer = tn_net_accept(l, 1000, 0); CHECK(peer >= 0, "native IPv6 TCP accept"); drop(peer); drop(c); drop(l);
    }
    puts("dual=ok");
}
static void options(void) {
    int64_t l = tn_net_listen_options(lo4, 4, 0, 0, 8, 0), c, peer; int option, enabled, side;
    CHECK(l >= 0, "TCP options listener"); if (l < 0) return;
    c = tn_net_connect(lo4, 4, port(l), 0, 1000, 0); peer = tn_net_accept(l, 1000, 0);
    CHECK(c >= 0 && peer >= 0, "TCP options pair");
    if (c >= 0 && peer >= 0) for (side = 0; side < 2; side++) {
        int64_t h = side ? peer : c;
        /* Test-only layout: net.c deliberately keeps the OS socket in its first field. */
        native_socket s; memcpy(&s, (void*)(intptr_t)h, sizeof s);
        for (option = 0; option < 2; option++) for (enabled = 1; enabled >= 0; enabled--) {
            /* Winsock may return a one-byte boolean; keep the unused bytes zero. */
            int actual = 0; native_len len = sizeof actual;
            CHECK(tn_net_set_option(h, option, enabled) == 0, "set option=%d value=%d side=%d", option, enabled, side);
            CHECK(getsockopt(s, option ? SOL_SOCKET : IPPROTO_TCP, option ? SO_KEEPALIVE : TCP_NODELAY, (char*)&actual, &len) == 0 && !!actual == enabled, "native option=%d expected=%d actual=%d", option, enabled, actual);
            CHECK(tn_net_get_option(h, option) == actual, "bridge reports the effective TCP flag");
        }
        for (option = 2; option < 4; option++) {
            int actual = 0; native_len len = sizeof actual;
            CHECK(tn_net_set_option(h, option, 0) == -1, "zero buffer size rejects input");
            CHECK(tn_net_set_option(h, option, 16384) == 0, "set socket buffer");
            CHECK(getsockopt(s, SOL_SOCKET, option == 2 ? SO_SNDBUF : SO_RCVBUF, (char*)&actual, &len) == 0
                  && actual > 0 && tn_net_get_option(h, option) == actual, "report effective buffer size");
        }
        CHECK(tn_net_set_option(h, 5, 41) == 0 && tn_net_get_option(h, 5) == 41, "IPv4 unicast TTL");
        CHECK(tn_net_set_option(h, 5, 256) == -1, "reject TTL beyond an octet");
#ifdef _WIN32
        CHECK(tn_net_set_option(h, 7, 40) == -15 && tn_net_get_option(h, 7) == -15, "Winsock traffic class is unsupported");
#else
        CHECK(tn_net_set_option(h, 7, 40) == 0 && tn_net_get_option(h, 7) == 40, "IPv4 traffic class");
#endif
        CHECK(tn_net_set_option(h, INT64_MAX, 1) == -1, "unknown option rejects input");
        CHECK(tn_net_get_option(h, INT64_MAX) == -1, "unknown option rejects query");
#if defined(__linux__) && defined(TCP_USER_TIMEOUT) && defined(TCP_CORK) && defined(TCP_QUICKACK)
        const int native_options[] = {TCP_USER_TIMEOUT, TCP_CORK, TCP_QUICKACK};
        const int enabled_options[] = {4000, 1, 1};
        CHECK(tn_net_set_option(h, 12, -1) == -1 && tn_net_set_option(h, 12, (int64_t)INT_MAX + 1) == -1,
              "user timeout rejects out-of-range values");
        for (int field = 0; field < 3; ++field) {
            for (int on = 0; on < 2; ++on) {
                int setting = on ? enabled_options[field] : 0;
                int actual = -1; native_len size = sizeof actual;
                CHECK(tn_net_set_option(h, 12 + field, setting) == 0, "set advanced TCP option %d", field);
                CHECK(getsockopt(s, IPPROTO_TCP, native_options[field], (char*)&actual, &size) == 0 &&
                      actual == setting && tn_net_get_option(h, 12 + field) == actual,
                      "advanced TCP option %d expected %d, got %d", field, setting, actual);
            }
        }
#else
        for (int option_id = 12; option_id < 15; ++option_id) {
            CHECK(tn_net_set_option(h, option_id, 1) == -15 && tn_net_get_option(h, option_id) == -15,
                  "advanced TCP option %d is unsupported", option_id);
        }
#endif
    }
    drop(peer); drop(c); drop(l); puts("options=ok");
}
static void multicast_source_v4(void) {
    static const uint8_t group[16] = {232, 42, 77, 9}, other[16] = {127, 0, 0, 2};
    static const uint8_t wildcard[16] = {0};
    int64_t sender = tn_net_udp_bind(lo4, 4, 0, 0, 0);
    int64_t listener = tn_net_udp_bind(wildcard, 4, 0, 0, 0);
    CHECK(sender >= 0 && listener >= 0, "IPv4 source-specific sockets");
    if (sender >= 0 && listener >= 0) {
        uint8_t data[4], from[24];
        int p = port(listener);
        CHECK(tn_net_udp_multicast(sender, 4, 2, NULL, lo4, 0) == 0, "send over loopback");
        CHECK(tn_net_udp_multicast_source(listener, 4, 0, group, other, lo4, 0) == 0, "join with another source");
        CHECK(tn_net_udp_send(sender, (const uint8_t*)"x", 1, group, 4, p, 0, 1000, 0) == 1,
              "send packet from excluded source");
        CHECK(tn_net_udp_recv(listener, data, sizeof data, from, 75, 0) == -9, "discard excluded source");
        CHECK(tn_net_udp_multicast_source(listener, 4, 1, group, other, lo4, 0) == 0, "leave first source");
        CHECK(tn_net_udp_multicast_source(listener, 4, 0, group, lo4, lo4, 0) == 0, "join with actual source");
        CHECK(tn_net_udp_send(sender, (const uint8_t*)"y", 1, group, 4, p, 0, 1000, 0) == 1,
              "send packet from included source");
        CHECK(tn_net_udp_recv(listener, data, sizeof data, from, 1000, 0) == 1 && data[0] == 'y',
              "receive only included source");
        CHECK(tn_net_udp_multicast_source(listener, 4, 1, group, lo4, lo4, 0) == 0, "leave included source");
        CHECK(tn_net_udp_send(sender, (const uint8_t*)"z", 1, group, 4, p, 0, 1000, 0) == 1 &&
              tn_net_udp_recv(listener, data, sizeof data, from, 75, 0) == -9, "leave stops delivery");
    }
    drop(listener); drop(sender);
}
static void multicast_v4(void) {
    int64_t h = tn_net_udp_bind(lo4, 4, 0, 0, 0);
    CHECK(h >= 0, "IPv4 multicast socket");
    if (h < 0) return;
    CHECK(tn_net_udp_multicast_get(h, 4, 2) == 0, "default outgoing interface");
    CHECK(tn_net_udp_multicast(h, 4, 2, NULL, lo4, 0) == 0, "set IPv4 loopback interface");
    const int64_t loopback_interface = (INT64_C(1) << 32) | INT64_C(0x7f000001);
    int64_t selected = tn_net_udp_multicast_get(h, 4, 2);
    CHECK(selected == loopback_interface, "query IPv4 loopback interface, got %llx", (unsigned long long)selected);
#ifdef _WIN32
    const uint8_t encoded_index[4] = {0, 0, 0, 1};
    CHECK(tn_net_udp_multicast(h, 4, 2, NULL, encoded_index, 0) == 0, "set Winsock IPv4 interface by index");
    selected = tn_net_udp_multicast_get(h, 4, 2);
    CHECK(selected == 1, "query Winsock IPv4 index, got %llx", (unsigned long long)selected);
#endif
    CHECK(tn_net_udp_multicast(h, 4, 3, NULL, NULL, 0) == 0 &&
          tn_net_udp_multicast_get(h, 4, 3) == 0, "disable IPv4 loopback");
    CHECK(tn_net_udp_multicast(h, 4, 4, NULL, NULL, 17) == 0 &&
          tn_net_udp_multicast_get(h, 4, 4) == 17, "query IPv4 multicast TTL");
    CHECK(tn_net_udp_multicast_get(h, 4, 1) == -1, "reject query for a membership operation");
    drop(h);
}
static void multicast_v6(void) {
    if (!ipv6_available()) { puts("multicast=ipv6_unavailable"); return; }
#ifdef _WIN32
    unsigned int index = 1; /* Windows loopback pseudo-interface. */
#else
    unsigned int index = if_nametoindex("lo");
    if (!index) index = if_nametoindex("lo0");
#endif
    CHECK(index != 0, "loopback index");
    if (!index) return;
    const uint8_t group[16] = {0xff, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x12, 0x34};
    int64_t h = tn_net_udp_bind(any6, 6, 0, 0, 1);
    CHECK(h >= 0, "IPv6 multicast socket");
    if (h < 0) return;
    CHECK(tn_net_set_option(h, 6, 37) == 0 && tn_net_get_option(h, 6) == 37, "IPv6 unicast hop limit");
#ifdef _WIN32
    CHECK(tn_net_set_option(h, 8, 40) == -15 && tn_net_get_option(h, 8) == -15, "Winsock IPv6 traffic class is unsupported");
#else
    CHECK(tn_net_set_option(h, 8, 40) == 0 && tn_net_get_option(h, 8) == 40, "IPv6 traffic class");
#endif
    CHECK(tn_net_udp_multicast_get(h, 6, 2) == 0, "default IPv6 multicast interface");
    CHECK(tn_net_udp_multicast(h, 6, 2, NULL, NULL, index) == 0 &&
          tn_net_udp_multicast_get(h, 6, 2) == index, "outgoing IPv6 interface");
    CHECK(tn_net_udp_multicast(h, 6, 3, NULL, NULL, 0) == 0 &&
          tn_net_udp_multicast_get(h, 6, 3) == 0, "IPv6 multicast loopback");
    CHECK(tn_net_udp_multicast(h, 6, 4, NULL, NULL, 31) == 0 &&
          tn_net_udp_multicast_get(h, 6, 4) == 31, "IPv6 multicast hops");
    CHECK(tn_net_udp_multicast(h, 6, 0, group, NULL, index) == 0, "join IPv6 multicast");
    CHECK(tn_net_udp_multicast(h, 6, 1, group, NULL, index) == 0, "leave IPv6 multicast");
    CHECK(tn_net_udp_multicast(h, 6, 0, lo6, NULL, index) == -1, "reject unicast membership");
    const uint8_t ssm_group[16] = {0xff, 0x32, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x12, 0x34};
    CHECK(tn_net_udp_multicast_source(h, 6, 0, ssm_group, lo6, NULL, index) == 0, "join IPv6 with a source");
    CHECK(tn_net_udp_multicast_source(h, 6, 1, ssm_group, lo6, NULL, index) == 0, "leave IPv6 source");
    drop(h);
}
int64_t tn_net_happy_connect(const uint8_t*, int64_t, int64_t, int64_t);
extern int tn_happy_test_closed, tn_happy_test_starts;
static void happy_stagger(void) {
    int family = ipv6_available() ? 6 : 4;
    const uint8_t* loopback = family == 6 ? lo6 : lo4;
    int64_t listener = tn_net_listen_options(loopback, family, 0, 0, 4, 0);
    CHECK(listener >= 0, "dial listener");
    if (listener < 0) return;
    int p = port(listener);
    /* The instrumented runtime parks the marked first socket until the real second connects. */
    uint8_t records[3][24] = {{127, 0, 0, 1}, {127, 0, 0, 1}, {0}};
    records[0][16] = 1;
    records[0][18] = 4;
    records[0][19] = 1;
    memcpy(records[1], records[0], sizeof records[0]);
    int last = family == 6 ? 2 : 1;
    memcpy(records[last], loopback, 16);
    records[last][16] = (uint8_t)p;
    records[last][17] = (uint8_t)(p >> 8);
    records[last][18] = (uint8_t)family;
    records[last][19] = 0;
    int64_t started = tn_clock_monotonic_ns();
    int64_t client = tn_net_happy_connect(records[0], last + 1, started + 2000000000, 0);
    CHECK(client >= 0, "later candidate connects");
    CHECK(tn_clock_monotonic_ns() - started >= 200000000, "attempt is staggered");
    CHECK(tn_happy_test_closed == 1, "stalled candidate is disposed before returning");
    CHECK(tn_happy_test_starts == 2, "alternate address families before starting a third attempt");
    if (client >= 0) {
        int64_t peer = tn_net_accept(listener, 300, 0);
        CHECK(peer >= 0, "winner reached listener");
        drop(peer);
    }
    drop(client);
    drop(listener);
    int64_t expired = tn_net_happy_connect(records[0], 1, tn_clock_monotonic_ns() + 40000000, 0);
    CHECK(expired == -9, "stalled candidate meets global deadline");
    CHECK(tn_happy_test_closed == 2, "deadline disposes stalled socket");
}
static void icmp(void) {
#ifdef _WIN32
    int64_t closed = tn_net_udp_bind(lo4, 4, 0, 0, 0), a = tn_net_udp_bind(lo4, 4, 0, 0, 0), b;
    int p; uint8_t buf[8], from[24]; int64_t start, r;
    CHECK(closed >= 0 && a >= 0, "ICMP sockets"); if (closed < 0 || a < 0) { drop(closed); drop(a); return; }
    p = port(closed); drop(closed);
    CHECK(send_to(a, "i", 1, p) == 1, "send to just-closed UDP endpoint");
    start = tn_clock_monotonic_ns(); r = tn_net_udp_recv(a, buf, sizeof buf, from, 120, 0);
    CHECK(r == -9, "ICMP reset suppressed; receive must time out, got %lld", (long long)r);
    CHECK(tn_clock_monotonic_ns() - start >= 80000000, "receive waited rather than reporting reset");
    b = tn_net_udp_bind(lo4, 4, 0, 0, 0); CHECK(b >= 0, "ICMP recovery sender");
    if (b >= 0) { CHECK(send_to(b, "a", 1, port(a)) == 1, "send after ICMP"); CHECK(tn_net_udp_recv(a, buf, sizeof buf, from, 1000, 0) == 1 && buf[0] == 'a', "usable after ICMP"); }
    drop(b); drop(a); puts("icmp=ok");
#else
    puts("icmp=windows_only");
#endif
}
int main(int argc, char** argv) {
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc != 2) return 2;
    /* Initialize Winsock through the public bridge before the independent native probe. */
    { int64_t h = tn_net_udp_bind(lo4, 4, 0, 0, 0); CHECK(h >= 0, "initial IPv4 bind"); drop(h); }
    if (!strcmp(argv[1], "echo")) { echo(4); if (ipv6_available()) echo(6); }
    else if (!strcmp(argv[1], "connected")) { connected(4); if (ipv6_available()) connected(6); }
    else if (!strcmp(argv[1], "reuse-port")) {
        reuse_port(4, 0); reuse_port(4, 1);
        if (ipv6_available()) { reuse_port(6, 0); reuse_port(6, 1); }
    }
    else if (!strcmp(argv[1], "packet-info")) {
        packet_info(4, 4, 0);
        if (ipv6_available()) { packet_info(6, 6, 1); packet_info(6, 4, 0); }
    }
    else if (!strcmp(argv[1], "fast-open") || !strcmp(argv[1], "fast-open-syn") || !strcmp(argv[1], "fast-open-fallback")) {
        int expect_syn_data = -1;
        if (!strcmp(argv[1], "fast-open-syn")) expect_syn_data = 1;
        if (!strcmp(argv[1], "fast-open-fallback")) expect_syn_data = 0;
        fast_open(4, expect_syn_data);
        if (ipv6_available()) fast_open(6, expect_syn_data);
    }
    else if (!strcmp(argv[1], "validation")) validation();
    else if (!strcmp(argv[1], "datagrams")) datagrams();
    else if (!strcmp(argv[1], "stopped")) stopped();
    else if (!strcmp(argv[1], "dual")) dual();
    else if (!strcmp(argv[1], "options")) options();
    else if (!strcmp(argv[1], "icmp")) icmp();
    else if (!strcmp(argv[1], "happy-stagger")) happy_stagger();
    else if (!strcmp(argv[1], "multicast-v4")) multicast_v4();
    else if (!strcmp(argv[1], "multicast-source")) multicast_source_v4();
    else if (!strcmp(argv[1], "multicast-v6")) multicast_v6();
    else return 2;
    printf("failures=%d\n", failures); return failures != 0;
}


