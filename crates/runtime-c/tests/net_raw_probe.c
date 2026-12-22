/* Concatenated after net.c and net_udp.c for Linux raw-IP conformance. */
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <stdio.h>
#include <time.h>

void tn_gc_blocking_call(void (*fn)(void*), void* p) { fn(p); }
int64_t tn_cancel_wait_handle(int64_t token) { (void)token; return 0; }
int64_t tn_cancel_is_set(int64_t token) { return token == 1; }
int64_t tn_clock_monotonic_ns(void) {
    struct timespec t;
    assert(clock_gettime(CLOCK_MONOTONIC, &t) == 0);
    return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}

static int roundtrip(const uint8_t* loopback, int family) {
    const uint8_t payload[]={0x51,0x24,0xaf,0x00};
    int64_t h=tn_net_raw_bind(loopback,family,0,253);
#ifndef TN_REQUIRE_RAW
    if (h==-NE_DENIED || h==-NE_UNSUPPORTED) return 0;
#endif
    assert(h>0);
    uint8_t bytes[100], from[24];
    assert(tn_net_udp_send(h,payload,sizeof payload,loopback,family,0,0,500,0)==sizeof payload);
    assert(tn_net_udp_recv(h,bytes,sizeof bytes,from,500,1)==-NE_CANCELLED);
    int64_t got=tn_net_udp_recv(h,bytes,sizeof bytes,from,500,0);
    assert(got>0 && from[18]==family && from[16]==0 && from[17]==0);
    size_t header=0;
    if (family==4) {
        assert((bytes[0]>>4)==4 && bytes[9]==253);
        header=(size_t)(bytes[0]&15)*4;
        assert(header>=20);
    }
    assert(got==(int64_t)(header+sizeof payload));
    assert(!memcmp(bytes+header,payload,sizeof payload));
    assert(tn_net_udp_send(h,payload,sizeof payload,loopback,family,0,0,500,0)==sizeof payload);
    assert(tn_net_udp_recv(h,bytes,1,from,500,0)==-NE_TOOBIG);
    assert(tn_net_udp_recv(h,bytes,sizeof bytes,from,25,0)==-NE_TIMEDOUT);
    assert(tn_net_close(h)==0);
    return 1;
}

int main(void) {
    const uint8_t v4[16]={127,0,0,1}, v6[16]={0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1};
    assert(tn_net_raw_bind(v4,4,0,0)==-NE_INVALID);
    assert(tn_net_raw_bind(v4,4,0,255)==-NE_INVALID);
    int ipv4=roundtrip(v4,4);
    int ipv6=roundtrip(v6,6);
    printf("raw IPv4=%d IPv6=%d\n",ipv4,ipv6);
    return 0;
}
