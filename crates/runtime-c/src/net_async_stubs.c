/* std.context imports the network surface without activating its native fragment.
   Match the legacy weak bridges: canonical cold Tasks settle as Unsupported. */
static int64_t tn_net_async_unsupported_probe(void* state, tn_async_io_result* out, uintptr_t* waitable, int64_t* events) {
    (void)state; (void)waitable; (void)events; out->value=-15; out->code=0; return 1;
}
static void tn_net_async_unsupported_destroy(void* state, int64_t mode) { (void)state; (void)mode; }
static uintptr_t tn_net_async_unsupported_task(void) {
    const tn_async_io_spec spec={-1,0,tn_net_async_unsupported_probe,tn_net_async_unsupported_destroy};
    return tn_async_io_new(&spec,0);
}
TN_NET_WEAK uintptr_t tn_net_async_ready_task(int64_t h,int64_t mask,int64_t deadline,int64_t token) {
    (void)h;(void)mask;(void)deadline;(void)token;return tn_net_async_unsupported_task();
}
TN_NET_WEAK uintptr_t tn_net_async_accept_task(int64_t h,int64_t deadline,int64_t token) {
    (void)h;(void)deadline;(void)token;return tn_net_async_unsupported_task();
}
TN_NET_WEAK uintptr_t tn_net_async_connect_fast_open_task(const uint8_t* a,int64_t f,int64_t p,int64_t s,const uint8_t* d,int64_t n,int64_t deadline,int64_t token) {
    (void)a;(void)f;(void)p;(void)s;(void)d;(void)n;(void)deadline;(void)token;return tn_net_async_unsupported_task();
}
TN_NET_WEAK uintptr_t tn_net_async_connect_task(const uint8_t* a,int64_t family,int64_t port,int64_t scope,int64_t deadline,int64_t token) {
    (void)a;(void)family;(void)port;(void)scope;(void)deadline;(void)token;return tn_net_async_unsupported_task();
}
TN_NET_WEAK uintptr_t tn_net_async_unix_accept_task(int64_t h,int64_t deadline,int64_t token) {
    (void)h;(void)deadline;(void)token;return tn_net_async_unsupported_task();
}
TN_NET_WEAK uintptr_t tn_net_async_unix_connect_task(const uint8_t* path,int64_t length,int64_t deadline,int64_t token) {
    (void)path;(void)length;(void)deadline;(void)token;return tn_net_async_unsupported_task();
}
TN_NET_WEAK uintptr_t tn_net_async_happy_connect_task(const uint8_t* a,int64_t count,int64_t deadline,int64_t token) {
    (void)a;(void)count;(void)deadline;(void)token;return tn_net_async_unsupported_task();
}
TN_NET_WEAK uintptr_t tn_net_async_resolve_task(const uint8_t* name,int64_t len,int64_t port,int64_t deadline,int64_t token) {
    (void)name;(void)len;(void)port;(void)deadline;(void)token;return tn_net_async_unsupported_task();
}
TN_NET_WEAK uintptr_t tn_net_async_resolve_dns_task(const uint8_t* name,int64_t len,int64_t port,int64_t deadline,int64_t token) {
    (void)name;(void)len;(void)port;(void)deadline;(void)token;return tn_net_async_unsupported_task();
}
TN_NET_WEAK uintptr_t tn_net_async_resolve_dns_options_task(const uint8_t* name,int64_t len,int64_t port,int64_t deadline,int64_t token,const uint8_t* options,int64_t options_len) {
    (void)name;(void)len;(void)port;(void)deadline;(void)token;(void)options;(void)options_len;return tn_net_async_unsupported_task();
}
TN_NET_WEAK int64_t tn_net_async_try_read(int64_t h,uint8_t* data,int64_t len,int64_t deadline,int64_t token,tn_async_io_result* out) {
    (void)h;(void)data;(void)len;(void)deadline;(void)token;out->value=-15;out->code=0;return 1;
}
TN_NET_WEAK int64_t tn_net_async_try_write(int64_t h,const uint8_t* data,int64_t len,int64_t deadline,int64_t token,tn_async_io_result* out) {
    (void)h;(void)data;(void)len;(void)deadline;(void)token;out->value=-15;out->code=0;return 1;
}
TN_NET_WEAK int64_t tn_net_async_try_udp_send(int64_t h,const uint8_t* data,int64_t len,const uint8_t* a,int64_t family,int64_t port,int64_t scope,int64_t deadline,int64_t token,tn_async_io_result* out) {
    (void)h;(void)data;(void)len;(void)a;(void)family;(void)port;(void)scope;(void)deadline;(void)token;out->value=-15;out->code=0;return 1;
}
TN_NET_WEAK int64_t tn_net_async_try_udp_recv_packet(int64_t h, uint8_t* data, int64_t len, uint8_t* from, uint8_t* info, int64_t deadline, int64_t token, tn_async_io_result* out) {
    (void)h; (void)data; (void)len; (void)from; (void)info; (void)deadline; (void)token;
    out->value = -15; out->code = 0; return 1;
}
TN_NET_WEAK int64_t tn_net_async_try_udp_recv(int64_t h,uint8_t* data,int64_t len,uint8_t* from,int64_t deadline,int64_t token,tn_async_io_result* out) {
    (void)h;(void)data;(void)len;(void)from;(void)deadline;(void)token;out->value=-15;out->code=0;return 1;
}
