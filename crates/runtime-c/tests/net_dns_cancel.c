#ifndef _GNU_SOURCE
#define _GNU_SOURCE 1
#endif
#define _CRT_SECURE_NO_WARNINGS 1
/* Real cancellation conformance. The legacy harness exposes pool accounting;
   only its OS-resolver boundary is fake, and the explicit backend uses c-ares. */
#define TN_NET_ASYNC_RUNTIME 1
#define TN_DNS_CARES_RUNTIME 1
#define TN_TEST_DNS_CARES 1
#include <ares.h>
#include "../src/async_io.h"
#define main legacy_dns_main
#include "net_dns.c"
#undef main

static int fail_channel_init;
static int64_t observed_sockets[128];
static void tn_dns_cares_socket_state(void*,ares_socket_t,int,int);
static void observe_socket(void* state,ares_socket_t fd,int readable,int writable) {
    if(readable || writable) {
        int64_t value=(int64_t)fd+1;
        for(int i=0;i<128;i++) if(LOAD(observed_sockets[i])==value) goto recorded;
        for(int i=0;i<128;i++) {
            int64_t empty=0;
            if(__atomic_compare_exchange_n(&observed_sockets[i],&empty,value,0,__ATOMIC_SEQ_CST,__ATOMIC_SEQ_CST)) goto recorded;
        }
        CHECK(0);
    }
recorded:
    tn_dns_cares_socket_state(state,fd,readable,writable);
}
static void sockets_closed(int minimum) {
    int count=0;
    for(int i=0;i<128;i++) {
        int64_t value=LOAD(observed_sockets[i]); if(!value) continue;
        int kind; ares_socklen_t len=sizeof kind;
        CHECK(getsockopt((tn_sock)(value-1),SOL_SOCKET,SO_TYPE,(char*)&kind,&len)!=0);
        STORE(observed_sockets[i],0); count++;
    }
    CHECK(count>=minimum);
}
static int init_channel(ares_channel_t** out, struct ares_options* options, int mask) {
    if (LOAD(fail_channel_init)) return ARES_ENOMEM;
    struct ares_options observed=*options; observed.sock_state_cb=observe_socket;
    return ares_init_options(out, &observed, mask);
}
#define ares_init_options init_channel
#define calloc counted_calloc
#define free counted_free
#include "../src/net_dns_cares.c"
#undef ares_init_options
#undef calloc
#undef free

/* These probes capture the real leaf ABI; canonical Task/GC coverage is in the
   public driver tests. */
typedef struct { tn_async_io_spec spec; void* state; tn_async_io_result result; } dns_leaf;
uintptr_t tn_async_io_new(const tn_async_io_spec* spec, void* state) {
    dns_leaf* l = calloc(1, sizeof *l); CHECK(l); l->spec=*spec; l->state=state; return (uintptr_t)l;
}
static void numeric(void) {
    int64_t h=tn_net_resolve_dns((const uint8_t*)"127.0.0.1",9,43210,5000,0);
    CHECK(h>0); CHECK(tn_net_resolve_len(h)==1);
    uint8_t endpoint[24]; CHECK(tn_net_resolve_addr(h,0,endpoint)==4);
    CHECK(endpoint[0]==127 && endpoint[3]==1 && endpoint[16]==202 && endpoint[17]==168);
    CHECK(tn_net_resolve_close(h)==0);
    puts("numeric=ok");
}

static dns_leaf* dns_task(const char* name, int64_t deadline, int64_t token) {
    return (dns_leaf*)tn_net_async_resolve_dns_task((const uint8_t*)name, strlen(name), 43210, deadline, token);
}
static int dns_probe(dns_leaf* l) {
    int stopped=tn_net_stopped(l->spec.deadline_ns,l->spec.token);
    if (stopped) { l->result.value=-stopped; l->result.code=0; return 1; }
    uintptr_t handle; int64_t events;
    return (int)l->spec.probe(l->state,&l->result,&handle,&events);
}
static void dns_finish(dns_leaf* l) {
    int64_t end=tn_clock_monotonic_ns()+5000000000LL;
    while(!dns_probe(l)) { CHECK(tn_clock_monotonic_ns()<end); pause_ms(1); }
}
static void dns_drop(dns_leaf* l,int mode) { l->spec.destroy(l->state,mode); free(l); }
static int64_t care_stat(int field) { return tn_dns_cares_test_stats(field); }
static void wait_stat(int field,int64_t value) {
    int64_t end=tn_clock_monotonic_ns()+5000000000LL;
    while(care_stat(field)!=value && tn_clock_monotonic_ns()<end) pause_ms(1);
    CHECK(care_stat(field)==value);
}
static int64_t receipts(void) {
    const char* path=getenv("TN_DNS_TEST_RECEIPTS"); CHECK(path);
    FILE* file=fopen(path,"rb"); if(!file) return 0;
    long long value=0; if(fscanf(file,"%lld",&value)!=1) value=0;
    fclose(file); return (int64_t)value;
}
static void wait_receipts(int64_t count) {
    int64_t end=tn_clock_monotonic_ns()+5000000000LL;
    while(receipts()<count && tn_clock_monotonic_ns()<end) pause_ms(1);
    CHECK(receipts()>=count);
}
static int64_t dns(const char* name) { return tn_net_resolve_dns((const uint8_t*)name,strlen(name),43210,3000,0); }
static void answer(const char* name) {
    int64_t h=dns(name); CHECK(h>0); CHECK(tn_net_resolve_len(h)==2);
    int mask=0;
    for(int i=0;i<2;i++) {
        uint8_t out[24]; int64_t family=tn_net_resolve_addr(h,i,out);
        CHECK(out[16]==202 && out[17]==168 && out[18]==0 && out[19]==0);
        if(family==4) { CHECK(out[0]==127 && out[3]==1); mask|=1; }
        else { CHECK(family==6 && out[15]==1); mask|=2; }
    }
    CHECK(mask==3); CHECK(tn_net_resolve_close(h)==0);
}
static void errors(void) {
    const char* invalid[]={"","bad name","bad..test","-bad.test","bad-.test","foo%1","::1%1","é.test","a..","."};
    for(size_t i=0;i<sizeof invalid/sizeof *invalid;i++) CHECK(dns(invalid[i])==-NE_INVALID);
    char longlabel[66]; memset(longlabel,'x',64); longlabel[64]=0; CHECK(dns(longlabel)==-NE_INVALID);
    int cancelled=1;
    CHECK(tn_net_resolve_dns((const uint8_t*)"ok.test",7,12,0,(int64_t)(intptr_t)&cancelled)==-NE_CANCELLED);
    CHECK(tn_net_resolve_dns((const uint8_t*)"ok.test",7,12,0,0)==-NE_TIMEDOUT);
    CHECK(care_stat(0)==0 && LOAD(thread_calls)==0);
    numeric();
    STORE(fail_alloc,1); CHECK(dns("ok.test")==-NE_OTHER && tn_net_last_code()==ENOMEM); STORE(fail_alloc,0);
    STORE(fail_notice,1); CHECK(dns("ok.test")==-NE_OTHER && tn_net_last_code()==ENOMEM); STORE(fail_notice,0);
    STORE(fail_channel_init,1); CHECK(dns("ok.test")==-NE_OTHER && tn_net_last_code()==ENOMEM); STORE(fail_channel_init,0);
    await_value(&allocations,1); await_value(&notices,1); CHECK(care_stat(1)==0);
    puts("validation/stop/alloc/init=ok");
}
static THREAD_FN dns_caller(void* p) {
    request* r=(request*)p;
    r->result=tn_net_resolve_dns((const uint8_t*)"hold.test",9,43210,r->timeout,(int64_t)(intptr_t)&r->token);
    r->returned_ns=tn_clock_monotonic_ns(); STORE(r->done,1); THREAD_END;
}
static void active_cancel(void) {
    request requests[4]={0}; thread callers[4];
    for(int i=0;i<4;i++) { requests[i].timeout=-1; start(&callers[i],dns_caller,&requests[i]); }
    wait_receipts(8); CHECK(care_stat(1)==4 && care_stat(3)==4);
    int64_t start_ns=tn_clock_monotonic_ns();
    for(int i=0;i<4;i++) STORE(requests[i].token,1);
    for(int i=0;i<4;i++) { join(callers[i]); CHECK(requests[i].result==-NE_CANCELLED); }
    wait_stat(1,0); sockets_closed(4); CHECK(care_stat(2)==4 && care_stat(4)==4 && care_stat(5)==4);
    printf("active_teardown_ms=%.3f\n",(tn_clock_monotonic_ns()-start_ns)/1000000.0);
    memset(requests,0,sizeof requests);
    for(int i=0;i<4;i++) { requests[i].timeout=-1; start(&callers[i],dns_caller,&requests[i]); }
    wait_receipts(16); CHECK(care_stat(1)==4 && care_stat(3)==8); /* All4 slots reused concurrently before any held reply is released. */
    for(int i=0;i<4;i++) STORE(requests[i].token,1);
    for(int i=0;i<4;i++) { join(callers[i]); CHECK(requests[i].result==-NE_CANCELLED); }
    wait_stat(1,0); CHECK(care_stat(2)==8); sockets_closed(4);
    answer("release.test"); pause_ms(30); CHECK(care_stat(5)==9);
    await_value(&allocations,1); await_value(&notices,1); CHECK(LOAD(thread_calls)==4);
    puts("active/capacity/no-late-callback=ok");
}
static void leaves(void) {
    dns_leaf* tasks[24]; int tokens[24]={0};
    for(int i=0;i<24;i++) {
        tasks[i]=dns_task("hold.test",-1,(int64_t)(intptr_t)&tokens[i]);
        CHECK(!dns_probe(tasks[i]));
        if(i<4) wait_receipts((i+1)*2);
    }
    CHECK(tn_dns_global->queued==16 && care_stat(1)==4 && LOAD(notices)==41);
    for(int i=4;i<24;i++) { STORE(tokens[i],1); dns_finish(tasks[i]); CHECK(tasks[i]->result.value==-NE_CANCELLED); dns_drop(tasks[i],2); }
    CHECK(tn_dns_global->queued==0 && LOAD(notices)==9);
    for(int i=0;i<4;i++) dns_drop(tasks[i],0); /* Drop alone requests teardown, without setting the tokens. */
    wait_stat(1,0); CHECK(care_stat(2)==4 && care_stat(5)==4); sockets_closed(4);
    for(int i=0;i<4;i++) {
        CHECK(tokens[i]==0); tasks[i]=dns_task("hold.test",-1,0); CHECK(!dns_probe(tasks[i]));
    }
    wait_receipts(16); CHECK(care_stat(1)==4 && care_stat(3)==8);
    for(int i=0;i<4;i++) dns_drop(tasks[i],0);
    wait_stat(1,0); CHECK(care_stat(2)==8); sockets_closed(4);
    answer("release.test"); pause_ms(30); CHECK(care_stat(5)==9);
    dns_leaf* late=dns_task("ok.test",-1,0); dns_finish(late); CHECK(late->result.value>0); dns_drop(late,1);
    await_value(&allocations,1); await_value(&notices,1); CHECK(LOAD(thread_calls)==4);
    puts("admission/drop/untaken/capacity=ok");
}
static THREAD_FN dns_signaled_caller(void* arg) {
    request* r=(request*)arg;
    r->result=tn_net_resolve_dns((const uint8_t*)"hold.test",9,43210,-1,(int64_t)(intptr_t)&signaled_flag);
    r->returned_ns=tn_clock_monotonic_ns(); STORE(r->done,1); THREAD_END;
}
static void signaled_latency(void) {
#ifdef _WIN32
    HANDLE event=CreateEventW(0,TRUE,FALSE,0); CHECK(event); signaled_handle=(int64_t)(intptr_t)event;
#else
    int fds[2]; CHECK(!pipe2(fds,O_NONBLOCK|O_CLOEXEC)); signaled_handle=fds[0];
#endif
    double api[100], teardown[100];
    for(int i=0;i<100;i++) {
        STORE(signaled_flag,0); STORE(waiting_token,0); request r={0}; thread caller_thread;
        start(&caller_thread,dns_signaled_caller,&r); wait_receipts((i+1)*2); await_value(&waiting_token,1);
        int64_t start_ns=tn_clock_monotonic_ns(); STORE(signaled_flag,1);
#ifdef _WIN32
        CHECK(SetEvent(event));
#else
        CHECK(write(fds[1],"x",1)==1);
#endif
        join(caller_thread); CHECK(r.result==-NE_CANCELLED); wait_stat(1,0);
        api[i]=(r.returned_ns-start_ns)/1000000.0;
        teardown[i]=(tn_clock_monotonic_ns()-start_ns)/1000000.0;
        sockets_closed(1); await_value(&allocations,1); await_value(&notices,1);
#ifdef _WIN32
        CHECK(ResetEvent(event));
#else
        char byte; CHECK(read(fds[0],&byte,1)==1);
#endif
    }
    qsort(api,100,sizeof *api,compare_latency); qsort(teardown,100,sizeof *teardown,compare_latency);
    printf("explicit_dns_signaled_p99_ms=%.3f teardown_p99_ms=%.3f\n",api[98],teardown[98]);
    CHECK(api[98]<2.0); CHECK(care_stat(2)==100 && care_stat(4)==100 && care_stat(5)==100);
#ifdef _WIN32
    CloseHandle(event);
#else
    close(fds[0]); close(fds[1]);
#endif
    puts("signaled-latency=ok");
}
static void mixed_pool(void) {
    request systems[4]={0}; thread callers[4]; STORE(entered,0); STORE(release_lookup,0);
    for(int i=0;i<4;i++) { systems[i].timeout=-1; start(&callers[i],caller,&systems[i]); }
    await_value(&entered,4);
    dns_leaf* expired=dns_task("ok.test",tn_clock_monotonic_ns()+50000000LL,0);
    CHECK(!dns_probe(expired)); dns_finish(expired); CHECK(expired->result.value==-NE_TIMEDOUT); dns_drop(expired,2);
    dns_leaf* waiting=dns_task("ok.test",-1,0); CHECK(!dns_probe(waiting));
    for(int i=0;i<4;i++) STORE(systems[i].token,1);
    for(int i=0;i<4;i++) { join(callers[i]); CHECK(systems[i].result==-NE_CANCELLED); }
    CHECK(care_stat(0)==0 && care_stat(3)==0 && LOAD(thread_calls)==4);
    STORE(release_lookup,1); dns_finish(waiting); CHECK(waiting->result.value>0);
    int64_t handle=waiting->result.value; dns_drop(waiting,2); tn_net_resolve_close(handle);
    await_value(&native_results,0); await_value(&allocations,1); await_value(&notices,1);
    puts("shared-legacy-explicit-pool=ok");
}
static void completion_races(void) {
    for(int i=0;i<100;i++) {
        int token=0; dns_leaf* task=dns_task("ok.test",-1,(int64_t)(intptr_t)&token);
        CHECK(!dns_probe(task));
        if(i%2) {
            tn_dns_async* state=(tn_dns_async*)task->state; int raw=0;
            CHECK(!tn_dns_wait_notice(&state->job->done,tn_clock_monotonic_ns()+3000000000LL,0,&raw));
        }
        STORE(token,1); dns_finish(task); CHECK(task->result.value==-NE_CANCELLED); dns_drop(task,2);
        await_value(&allocations,1); await_value(&notices,1); wait_stat(1,0);
    }
    CHECK(care_stat(0)==care_stat(2)); puts("completion-cancel-races=ok");
}
static void isolation(void) {
    dns_leaf* cancelled=dns_task("hold.test",-1,0);
    dns_leaf* kept=dns_task("hold.test",-1,0);
    CHECK(!dns_probe(cancelled)); CHECK(!dns_probe(kept)); wait_receipts(4);
    dns_drop(cancelled,0); wait_stat(1,1); CHECK(care_stat(2)==1);
    answer("release.test"); dns_finish(kept); CHECK(kept->result.value>0);
    int64_t handle=kept->result.value; dns_drop(kept,2); CHECK(tn_net_resolve_len(handle)==2);
    tn_net_resolve_close(handle); wait_stat(1,0); CHECK(care_stat(5)==3);
    await_value(&allocations,1); await_value(&notices,1); puts("independent-sibling=ok");
}
static void deadline(void) {
    int64_t before=receipts();
    dns_leaf* expired=dns_task("hold.test",tn_clock_monotonic_ns()+500000000LL,0);
    CHECK(!dns_probe(expired)); wait_receipts(before+2); dns_finish(expired);
    CHECK(expired->result.value==-NE_TIMEDOUT); dns_drop(expired,2); wait_stat(1,0);
    CHECK(care_stat(2)==1 && care_stat(4)==1); answer("ok.test"); answer("tcp.test");
    CHECK(dns("nxdomain.test")==-NE_NOTAVAIL);
    answer("release.test"); await_value(&allocations,1); await_value(&notices,1);
    puts("deadline/tcp/nxdomain=ok");
}
int64_t tn_net_dns_wire_query(const uint8_t*, int64_t, int64_t, int64_t, uint8_t*, int64_t);
int64_t tn_net_dns_wire_addresses(const uint8_t*, int64_t, const uint8_t*, int64_t, uint8_t*, int64_t);

static void encrypted_dns_wire(void) {
    uint8_t query[271], reply[128], addresses[16];
    const uint8_t name[] = "xn--bcher-kva.test.";
    int64_t length = tn_net_dns_wire_query(name, sizeof name - 1, 4, 0x1234, query, sizeof query);
    CHECK(length > 12 && length < (int64_t)sizeof query);
    CHECK(query[0] == 0x12 && query[1] == 0x34 && query[2] == 1 && query[5] == 1);
    CHECK(query[length - 4] == 0 && query[length - 3] == 1 && query[length - 1] == 1);
    CHECK(tn_net_dns_wire_query((const uint8_t*)"bad_underscore", 14, 4, 1, query, sizeof query) == -NE_INVALID);
    CHECK(tn_net_dns_wire_query(name, sizeof name - 1, 4, 0, query, 12) == -NE_TOOBIG);

    memcpy(reply, query, (size_t)length);
    reply[2] = 0x81; reply[3] = 0x80; reply[7] = 3;
    /* A terminal address arrives before its CNAME. An unrelated answer is ignored. */
    const uint8_t answers[] = {
        3,'e','n','d',0, 0,1,0,1,0,0,0,60,0,4, 127,0,0,77,
        0xc0,12, 0,5,0,1,0,0,0,60,0,2, 0xc0, (uint8_t)length,
        3,'b','a','d',0, 0,1,0,1,0,0,0,60,0,4, 192,0,2,1,
    };
    memcpy(reply + length, answers, sizeof answers);
    int64_t reply_len = length + sizeof answers;
    CHECK(tn_net_dns_wire_addresses(query, length, reply, reply_len, addresses, sizeof addresses) == 1);
    CHECK(!memcmp(addresses, (const uint8_t[]){127,0,0,77}, 4));
    CHECK(tn_net_dns_wire_addresses(query, length, reply, reply_len, addresses, 3) == -NE_TOOBIG);
    CHECK(tn_net_dns_wire_addresses(query, length, reply, reply_len - 1, addresses, sizeof addresses) == -NE_STATE);
    reply[1] ^= 1;
    CHECK(tn_net_dns_wire_addresses(query, length, reply, reply_len, addresses, sizeof addresses) == -NE_STATE);
    reply[1] ^= 1; reply[13] ^= 1;
    CHECK(tn_net_dns_wire_addresses(query, length, reply, reply_len, addresses, sizeof addresses) == -NE_STATE);
    reply[13] ^= 1; reply[2] |= 2;
    CHECK(tn_net_dns_wire_addresses(query, length, reply, reply_len, addresses, sizeof addresses) == -NE_STATE);
    reply[2] &= (uint8_t)~2;
    reply[length + 19 + 13] = 12;
    CHECK(tn_net_dns_wire_addresses(query, length, reply, reply_len, addresses, sizeof addresses) == -NE_STATE);
    reply[7] = 0; reply[3] = 0x83;
    CHECK(tn_net_dns_wire_addresses(query, length, reply, length, addresses, sizeof addresses) == 0);

    length = tn_net_dns_wire_query(name, sizeof name - 1, 6, 0, query, sizeof query);
    CHECK(length > 12 && query[length - 3] == 28);
    memcpy(reply, query, (size_t)length);
    reply[2] = 0x81; reply[3] = 0x80; reply[7] = 1;
    const uint8_t ipv6[] = {0xc0, 12, 0,28,0,1,0,0,0,60,0,16, 0x20,1,0x0d,0xb8,0,0,0,0,0,0,0,0,0,0,0,1};
    memcpy(reply + length, ipv6, sizeof ipv6);
    CHECK(tn_net_dns_wire_addresses(query, length, reply, length + sizeof ipv6, addresses, sizeof addresses) == 1);
    CHECK(!memcmp(addresses, ipv6 + 12, 16));
    puts("encrypted DNS wire=ok");
}

#include "../src/net_dns_http.c"

static void doh_response(const char* headers, const char* wire, const char* body, int eof) {
    int64_t response = tn_net_doh_response_new();
    CHECK(response > 0);
    int64_t status = 0;
    for (const char* p = headers; *p && status == 0; ++p)
        status = tn_net_doh_response_feed(response, (const uint8_t*)p, 1, 0);
    for (const char* p = wire; *p && status == 0; ++p)
        status = tn_net_doh_response_feed(response, (const uint8_t*)p, 1, 0);
    if (eof && status == 0) status = tn_net_doh_response_feed(response, NULL, 0, 1);
    if (body) {
        uint8_t output[32];
        CHECK(status == 1);
        CHECK(tn_net_doh_response_body(response, output, sizeof output) == (int64_t)strlen(body));
        CHECK(!memcmp(body, output, strlen(body)));
    } else CHECK(status == -NE_STATE);
    tn_net_doh_response_close(response);
}

static void encrypted_dns_http(void) {
    const char* ok = "HTTP/1.1 200 OK\r\nContent-Type: application/dns-message\r\n";
    doh_response(ok, "Content-Length: 12\r\n\r\nabcdefghijkl", "abcdefghijkl", 0);
    doh_response(ok, "Transfer-Encoding: chunked\r\n\r\n5;x=y\r\nabcde\r\n7\r\nfghijkl\r\n0\r\nX-End: yes\r\n\r\n", "abcdefghijkl", 0);
    doh_response(ok, "\r\nabcdefghijkl", "abcdefghijkl", 1);
    doh_response(ok, "Content-Length: 12\r\nTransfer-Encoding: chunked\r\n\r\n", NULL, 1);
    doh_response(ok, "Content-Length: 12\r\nContent-Length: 12\r\n\r\n", NULL, 1);
    doh_response(ok, "Content-Length: 12\r\n\r\nshort", NULL, 1);
    doh_response(ok, "Content-Length: 65536\r\n\r\n", NULL, 1);
    doh_response(ok, "Content-Length: 12\r\nContent-Encoding: gzip\r\n\r\nabcdefghijkl", NULL, 0);
    doh_response(ok, "Transfer-Encoding: chunked\r\n\r\nC\r\nabcdefghijkl\r\n0\r\nContent-Length: 12\r\n\r\n", NULL, 1);
    doh_response("HTTP/1.1 302 Found\r\nLocation: https://other.test/\r\n", "\r\n", NULL, 1);
    doh_response("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n", "Content-Length: 12\r\n\r\nabcdefghijkl", NULL, 1);
    const uint8_t host[] = "localhost";
    const uint8_t path[] = "/some-path?flag=1";
    const uint8_t query[12] = {0};
    uint8_t request[512];
    const char prefix[] = "POST /some-path?flag=1 HTTP/1.1\r\nHost: localhost:4443\r\n";
    int64_t size = tn_net_doh_request(host, sizeof host - 1, 4443, path, sizeof path - 1,
                                     query, sizeof query, request, sizeof request);
    CHECK(size > (int64_t)sizeof prefix);
    CHECK(memcmp(request, prefix, sizeof prefix - 1) == 0 && !memcmp(request + size - sizeof query, query, sizeof query));
    const uint8_t injection[] = "/ok\r\nX-Fake: true";
    const uint8_t broken_escape[] = "/%0";
    CHECK(tn_net_doh_request(host, 9, 443, injection, sizeof injection - 1, query, 12, request, 512) == -NE_INVALID);
    CHECK(tn_net_doh_request(host, 9, 443, broken_escape, sizeof broken_escape - 1, query, 12, request, 512) == -NE_INVALID);
    puts("DoH HTTP framing=ok");
}

int main(int argc,char** argv) {
    CHECK(argc==2);
    if(!strcmp(argv[1],"numeric")) numeric();
    else if(!strcmp(argv[1],"errors")) errors();
    else if(!strcmp(argv[1],"active")) active_cancel();
    else if(!strcmp(argv[1],"leaves")) leaves();
    else if(!strcmp(argv[1],"deadline")) deadline();
    else if(!strcmp(argv[1],"isolation")) isolation();
    else if(!strcmp(argv[1],"latency")) signaled_latency();
    else if(!strcmp(argv[1],"aliases")) { answer("alias"); puts("absolute-single-label=ok"); }
    else if(!strcmp(argv[1],"mixed")) mixed_pool();
    else if(!strcmp(argv[1],"races")) completion_races();
    else if(!strcmp(argv[1],"wire")) encrypted_dns_wire();
    else if(!strcmp(argv[1],"http")) encrypted_dns_http();
    else CHECK(0);
    puts("done"); return 0;
}
