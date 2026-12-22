/* Interpose only at the OS boundary; hold native lookups to test the real pool. */
#define _GNU_SOURCE 1
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
typedef HANDLE thread;
#define THREAD_FN DWORD WINAPI
#define THREAD_END return 0
static void pause_ms(int n) { Sleep(n); }
#else
#include <pthread.h>
#include <time.h>
#include <netdb.h>
typedef pthread_t thread;
#define THREAD_FN void*
#define THREAD_END return 0
static void pause_ms(int n) { struct timespec ts = {n / 1000, (n % 1000) * 1000000}; nanosleep(&ts, 0); }
#endif
#include "../src/net.c"

#define LOAD(x) __atomic_load_n(&(x), __ATOMIC_SEQ_CST)
#define STORE(x,v) __atomic_store_n(&(x), (v), __ATOMIC_SEQ_CST)
#define ADD(x,v) __atomic_add_fetch(&(x), (v), __ATOMIC_SEQ_CST)
#define CHECK(c) do { if (!(c)) { fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #c); exit(1); } } while (0)
void tn_gc_blocking_call(void (*fn)(void*), void* p) { fn(p); }
static int signaled_flag, waiting_token;
static int64_t signaled_handle;
int64_t tn_cancel_wait_handle(int64_t t) { return t==(int64_t)(intptr_t)&signaled_flag ? signaled_handle : 0; }
int64_t tn_cancel_is_set(int64_t t) { return t && LOAD(*(int*)(intptr_t)t); }
int64_t tn_clock_monotonic_ns(void) {
#ifdef _WIN32
    LARGE_INTEGER c, f; QueryPerformanceCounter(&c); QueryPerformanceFrequency(&f);
    return (c.QuadPart / f.QuadPart) * 1000000000 + (c.QuadPart % f.QuadPart) * 1000000000 / f.QuadPart;
#else
    struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
#endif
}
static void start(thread* t, THREAD_FN (*fn)(void*), void* p) {
#ifdef _WIN32
    *t = CreateThread(0, 0, fn, p, 0, 0); CHECK(*t);
#else
    CHECK(!pthread_create(t, 0, fn, p));
#endif
}
static void join(thread t) {
#ifdef _WIN32
    CHECK(WaitForSingleObject(t, 10000) == WAIT_OBJECT_0); CloseHandle(t);
#else
    CHECK(!pthread_join(t, 0));
#endif
}
static int allocations, peak_allocations, native_results, entered, release_lookup, calls, thread_calls, fail_thread, fail_alloc;
static void* counted_calloc(size_t n, size_t s) {
    if (LOAD(fail_alloc)) return 0;
    void* p = calloc(n,s);
    if (p) {
        int current=ADD(allocations,1), peak=LOAD(peak_allocations);
        while (current>peak && !__atomic_compare_exchange_n(&peak_allocations,&peak,current,0,__ATOMIC_SEQ_CST,__ATOMIC_SEQ_CST)) {}
    }
    return p;
}
static void counted_free(void* p) { if (p) ADD(allocations,-1); free(p); }
static int notices, notice_creations, fail_notice;
static intptr_t notice_handles[128];
static void track_notice(intptr_t handle) {
    for(int i=0;i<128;i++) { intptr_t empty=0; if(__atomic_compare_exchange_n(&notice_handles[i],&empty,handle,0,__ATOMIC_SEQ_CST,__ATOMIC_SEQ_CST)) { ADD(notices,1); ADD(notice_creations,1); return; } }
    CHECK(0);
}
static void untrack_notice(intptr_t handle) {
    for(int i=0;i<128;i++) { intptr_t expected=handle; if(__atomic_compare_exchange_n(&notice_handles[i],&expected,0,0,__ATOMIC_SEQ_CST,__ATOMIC_SEQ_CST)) { ADD(notices,-1); return; } }
}
#ifdef _WIN32
static HANDLE WINAPI counted_event(LPSECURITY_ATTRIBUTES a,BOOL manual,BOOL initial,LPCWSTR name) {
    if(LOAD(fail_notice)) { SetLastError(ERROR_NOT_ENOUGH_MEMORY); return 0; }
    HANDLE h=CreateEventW(a,manual,initial,name); if(h) track_notice((intptr_t)h); return h;
}
static BOOL WINAPI counted_close(HANDLE h) { untrack_notice((intptr_t)h); return CloseHandle(h); }
static DWORD WINAPI watched_wait(DWORD count,const HANDLE* objects,BOOL all,DWORD ms) {
    if(count==2 && (int64_t)(intptr_t)objects[1]==signaled_handle) STORE(waiting_token,1);
    return WaitForMultipleObjects(count,objects,all,ms);
}
#else
static int counted_pipe(int fds[2],int flags) {
    if(LOAD(fail_notice)) { errno=ENOMEM; return -1; }
    int rc=pipe2(fds,flags); if(!rc) {
        for(int i=0;i<2;i++) { CHECK(fcntl(fds[i],F_GETFD)&FD_CLOEXEC); CHECK(fcntl(fds[i],F_GETFL)&O_NONBLOCK); }
        track_notice((intptr_t)fds[0]+1);
    } return rc;
}
static int counted_close(int fd) { untrack_notice((intptr_t)fd+1); return close(fd); }
static int watched_poll(struct pollfd* fds,nfds_t count,int ms) {
    if(count==2 && fds[1].fd==signaled_handle) STORE(waiting_token,1);
    return poll(fds,count,ms);
}
#endif
#ifdef _WIN32
static HANDLE WINAPI create_worker(LPSECURITY_ATTRIBUTES a, SIZE_T s, LPTHREAD_START_ROUTINE f, LPVOID p, DWORD flags, LPDWORD id) {
    if (ADD(thread_calls,1) == fail_thread) { SetLastError(ERROR_NOT_ENOUGH_MEMORY); return 0; }
    return CreateThread(a,s,f,p,flags,id);
}
typedef ADDRINFOW dns_info;
#else
static int create_worker(pthread_t* t, const pthread_attr_t* a, void* (*f)(void*), void* p) {
    if (ADD(thread_calls,1) == fail_thread) return EAGAIN;
    return pthread_create(t,a,f,p);
}
typedef struct addrinfo dns_info;
#endif
#ifndef NET_DNS_REAL
#ifdef _WIN32
static int WSAAPI fake_resolve(PCWSTR host, PCWSTR port, const ADDRINFOW* hints, PADDRINFOW* out) {
    char name[1100]; CHECK(WideCharToMultiByte(CP_UTF8,0,host,-1,name,sizeof name,0,0));
#else
static int fake_resolve(const char* host, const char* port, const struct addrinfo* hints, struct addrinfo** out) {
    const char* name = host;
#endif
    (void)port; CHECK(hints->ai_socktype == SOCK_STREAM); CHECK(hints->ai_flags & AI_NUMERICSERV);
    ADD(calls,1);
    if (!strcmp(name,"hold")) { ADD(entered,1); while (!LOAD(release_lookup)) pause_ms(1); CHECK(!strcmp(name,"hold")); }
    if (!strcmp(name,"again")) return EAI_AGAIN;
    if (!strcmp(name,"noname")) return EAI_NONAME;
    if (!strcmp(name,"family")) return EAI_FAMILY;
    if (!strcmp(name,"badflags")) return EAI_BADFLAGS;
    if (!strcmp(name,"service")) return EAI_SERVICE;
    if (!strcmp(name,"socktype")) return EAI_SOCKTYPE;
    if (!strcmp(name,"memory")) return EAI_MEMORY;
#ifdef EAI_SYSTEM
    if (!strcmp(name,"system")) { errno = EACCES; return EAI_SYSTEM; }
#endif
    if (!strcmp(name,"empty")) { *out = 0; return 0; }
    int n = !strcmp(name,"many") ? 37 : !strcmp(name,"mixed") ? 3 : 2;
    dns_info** tail = out;
    for (int i=0; i<n; i++) {
        dns_info* a = calloc(1,sizeof *a); CHECK(a); ADD(native_results,1);
        a->ai_family = i%2 ? AF_INET6 : AF_INET; a->ai_socktype = SOCK_STREAM;
        a->ai_addrlen = i%2 ? sizeof(struct sockaddr_in6) : sizeof(struct sockaddr_in);
        a->ai_addr = calloc(1,a->ai_addrlen); CHECK(a->ai_addr);
        if (i%2) { struct sockaddr_in6* v = (void*)a->ai_addr; v->sin6_family=AF_INET6; ((uint8_t*)&v->sin6_addr)[15]=1; v->sin6_scope_id=17; }
        else { struct sockaddr_in* v = (void*)a->ai_addr; v->sin_family=AF_INET; ((uint8_t*)&v->sin_addr)[0]=127; ((uint8_t*)&v->sin_addr)[3]=1; }
        if (!strcmp(name,"unsupported") || (!strcmp(name,"mixed") && i==0)) a->ai_family=AF_UNSPEC;
        *tail=a; tail=&a->ai_next;
    }
    return 0;
}
#ifdef _WIN32
static void WSAAPI fake_free(PADDRINFOW a) {
#else
static void fake_free(struct addrinfo* a) {
#endif
    while (a) { dns_info* next=a->ai_next; free(a->ai_addr); free(a); ADD(native_results,-1); a=next; }
}
#ifdef _WIN32
#define GetAddrInfoW fake_resolve
#define FreeAddrInfoW fake_free
#else
#define getaddrinfo fake_resolve
#define freeaddrinfo fake_free
#endif
#endif
#define calloc counted_calloc
#define free counted_free
#ifdef _WIN32
#define CreateThread create_worker
#define WaitForMultipleObjects watched_wait
#define CreateEventW counted_event
#define CloseHandle counted_close
#else
#define pthread_create create_worker
#define poll watched_poll
#define pipe2 counted_pipe
#define close counted_close
#endif
#if __has_include("../src/net_dns.c")
#include "../src/net_dns.c"
#else
/* Red baseline: the existing provider has no DNS surface. */
static int64_t tn_net_resolve(const uint8_t* n,int64_t l,int64_t p,int64_t d,int64_t t) { return -15; }
static int64_t tn_net_resolve_len(int64_t h) { return 0; }
static int64_t tn_net_resolve_addr(int64_t h,int64_t i,uint8_t* o) { return -15; }
static int64_t tn_net_resolve_close(int64_t h) { return 0; }
#endif
#undef calloc
#undef free
#undef CreateThread
#undef pthread_create
#undef WaitForMultipleObjects
#undef poll
#undef CreateEventW
#undef CloseHandle
#undef pipe2
#undef close

static void await_value(int* p, int n) { int64_t end=tn_clock_monotonic_ns()+5000000000LL; while (LOAD(*p)!=n && tn_clock_monotonic_ns()<end) pause_ms(1); CHECK(LOAD(*p)==n); }
typedef struct { int token, done; int64_t timeout, result, returned_ns; } request;
static THREAD_FN caller(void* p) {
    request* r=p; uint8_t* name=malloc(4); memcpy(name,"hold",4);
    r->result=tn_net_resolve(name,4,43210,r->timeout,(int64_t)(intptr_t)&r->token);
    memset(name,0,4); free(name); STORE(r->done,1); THREAD_END;
}
static THREAD_FN signaled_caller(void* p) {
    request* r=p;
    r->result=tn_net_resolve((const uint8_t*)"hold",4,43210,-1,(int64_t)(intptr_t)&signaled_flag);
    r->returned_ns=tn_clock_monotonic_ns();
    STORE(r->done,1); THREAD_END;
}
static int compare_latency(const void* a,const void* b) { double x=*(const double*)a,y=*(const double*)b; return (x>y)-(x<y); }
static void latency(void) {
    int exceeded=0;
#ifdef _WIN32
    HANDLE event=CreateEventW(0,TRUE,FALSE,0); CHECK(event); signaled_handle=(int64_t)(intptr_t)event;
#else
    int fds[2]; CHECK(!pipe2(fds,O_NONBLOCK|O_CLOEXEC)); signaled_handle=fds[0];
#endif
    for(int stage=0;stage<3;stage++) {
      request blockers[20]={0}; thread blocked[20]; int blocked_count=stage==0 ? 0 : stage==1 ? 4 : 20;
      STORE(entered,0); STORE(release_lookup,0);
      for(int i=0;i<blocked_count;i++) { blockers[i].timeout=-1; start(&blocked[i],caller,&blockers[i]); }
      if(blocked_count) { await_value(&entered,4); await_value(&allocations,1+blocked_count); }
      double samples[100], api_samples[100];
      for(int i=0;i<100;i++) {
        request r={0}; thread t;
        STORE(waiting_token,0); STORE(signaled_flag,0);
        if(!stage) { STORE(entered,0); STORE(release_lookup,0); }
        start(&t,signaled_caller,&r); if(!stage) await_value(&entered,1); await_value(&waiting_token,1);
        int64_t start_ns=tn_clock_monotonic_ns(); STORE(signaled_flag,1);
#ifdef _WIN32
        CHECK(SetEvent(event));
#else
        CHECK(write(fds[1],"x",1)==1);
#endif
        join(t); samples[i]=(tn_clock_monotonic_ns()-start_ns)/1000000.0; api_samples[i]=(r.returned_ns-start_ns)/1000000.0; CHECK(r.result==-10);
        if(!stage) STORE(release_lookup,1);
        await_value(&allocations,1+blocked_count); await_value(&native_results,0); CHECK(LOAD(notices)==1+blocked_count);
#ifdef _WIN32
        CHECK(ResetEvent(event));
#else
        char byte; CHECK(read(fds[0],&byte,1)==1);
#endif
      }
      qsort(samples,100,sizeof samples[0],compare_latency); qsort(api_samples,100,sizeof api_samples[0],compare_latency);
      /* NET-D8 measures return from the provider, not OS thread teardown. Keep
         join time visible separately so scheduler/teardown costs are not hidden. */
      printf("dns_%s_signaled_p99_ms=%.3f join_p99_ms=%.3f\n",stage==0 ? "active" : stage==1 ? "queued" : "admission",api_samples[98],samples[98]);
      for(int i=0;i<blocked_count;i++) STORE(blockers[i].token,1);
      for(int i=0;i<blocked_count;i++) { join(blocked[i]); CHECK(blockers[i].result==-10); }
      STORE(release_lookup,1); await_value(&allocations,1); await_value(&native_results,0); await_value(&notices,1);
      exceeded |= api_samples[98]>=2.0;
    }
#ifdef _WIN32
    CloseHandle(event);
#else
    close(fds[0]); close(fds[1]);
#endif
    CHECK(!exceeded);
}
static int64_t resolve(const char* s) { return tn_net_resolve((const uint8_t*)s,(int64_t)strlen(s),43210,5000,0); }
static THREAD_FN caller_error(void* p) {
    int raw=*(int*)p;
    for(int i=0;i<50;i++) {
        CHECK(resolve(raw==EAI_AGAIN ? "again" : "memory")==-99);
        pause_ms(1); CHECK(tn_net_last_code()==raw);
    }
    THREAD_END;
}
static void results(const char* name, int count) {
    int64_t h=resolve(name); CHECK(h>0); int64_t n=tn_net_resolve_len(h); CHECK(n>0); if(count) CHECK(n==count);
    for(int64_t i=0;i<n;i++) { uint8_t out[24]; int64_t family=tn_net_resolve_addr(h,i,out); CHECK(family==4 || family==6); CHECK(out[16]==202 && out[17]==168); CHECK(out[18]==0 && out[19]==0);
        if(family==4) CHECK(out[0]==127 && out[3]==1);
#ifndef NET_DNS_REAL
        else CHECK(out[15]==1 && out[20]==17);
#endif
    }
    uint8_t out[24]; CHECK(tn_net_resolve_addr(h,n,out)==-1); CHECK(tn_net_resolve_close(h)==0);
}
int main(int argc,char** argv) {
    CHECK(argc==2);
    if(!strcmp(argv[1],"latency")) { latency(); return 0; }
    if(!strcmp(argv[1],"init")) {
        fail_alloc=1; CHECK(resolve("ok")==-99 && tn_net_last_code()==ENOMEM); CHECK(LOAD(allocations)==0); fail_alloc=0;
        fail_notice=1; CHECK(resolve("ok")==-99 && tn_net_last_code()==ENOMEM); CHECK(LOAD(allocations)==0 && LOAD(notices)==0); fail_notice=0;
        for(int i=1;i<=4;i++) { fail_thread=LOAD(thread_calls)+i; CHECK(resolve("ok")==-99); CHECK(LOAD(allocations)==0 && LOAD(calls)==0 && LOAD(notices)==0); }
        fail_thread=0;
        results("ok",2); puts("init rollback/retry passed"); return 0;
    }
    if(!strcmp(argv[1],"real")) { results("localhost",0); results("127.0.0.1",0); results("::1",0); puts("real localhost/v4/v6/port passed"); return 0; }
    results("many",37); results("mixed",2); CHECK(resolve("unsupported")==-4);
    CHECK(resolve("")==-1); CHECK(resolve("bad name")==-1); CHECK(resolve("a\x7f")==-1); CHECK(resolve("\xc0\xaf")==-1); CHECK(resolve("\xed\xa0\x80")==-1);
    CHECK(tn_net_resolve((const uint8_t*)"a\0b",3,1,10,0)==-1);
    CHECK(tn_net_resolve((const uint8_t*)"a",1,65536,10,0)==-1);
    char long_name[1026]; memset(long_name,'a',sizeof long_name); long_name[1024]=0;
    results(long_name,2); long_name[1024]='a'; long_name[1025]=0; CHECK(resolve(long_name)==-1);
    results("\xc3\xa9",2); results("\xf0\x9f\x98\x80",2);
    CHECK(resolve("\xf4\x90\x80\x80")==-1); CHECK(resolve("\xe2\x82")==-1); CHECK(resolve("bad\n")==-1);
    CHECK(tn_net_resolve(0,1,1,1,0)==-1);
    CHECK(resolve("noname")==-4); CHECK(resolve("empty")==-4); CHECK(resolve("family")==-15); CHECK(resolve("badflags")==-1); CHECK(resolve("service")==-1); CHECK(resolve("socktype")==-1);
    CHECK(resolve("memory")==-99 && tn_net_last_code()==ENOMEM); CHECK(resolve("again")==-99 && tn_net_last_code()==EAI_AGAIN);
#ifdef EAI_SYSTEM
    CHECK(resolve("system")==-13 && tn_net_last_code()==EACCES);
#endif
    int preset=1, no_calls=LOAD(calls);
    CHECK(tn_net_resolve((const uint8_t*)"ok",2,7,-1,(int64_t)(intptr_t)&preset)==-10);
    CHECK(tn_net_resolve((const uint8_t*)"ok",2,7,0,0)==-9); CHECK(LOAD(calls)==no_calls);
    fail_alloc=1; CHECK(resolve("ok")==-99 && tn_net_last_code()==ENOMEM); fail_alloc=0;
    no_calls=LOAD(calls); fail_notice=1; CHECK(resolve("ok")==-99 && tn_net_last_code()==ENOMEM); fail_notice=0;
    CHECK(LOAD(allocations)==1 && LOAD(notices)==1 && LOAD(calls)==no_calls);
    thread errors[2]; int codes[2]={EAI_AGAIN,ENOMEM}; start(&errors[0],caller_error,&codes[0]); start(&errors[1],caller_error,&codes[1]); join(errors[0]); join(errors[1]);
    int baseline=LOAD(allocations), threads_before=LOAD(thread_calls);
    /* Exit-mode callers must not borrow a returning main frame. */
    static request r[20]; static thread t[20];
    for(int i=0;i<4;i++) { r[i].timeout=-1; start(&t[i],caller,&r[i]); }
    await_value(&entered,4);
    for(int i=4;i<20;i++) { r[i].timeout=-1; start(&t[i],caller,&r[i]); }
    await_value(&allocations,baseline+20);
    CHECK(LOAD(entered)==4); STORE(peak_allocations,baseline+20);
    int before=LOAD(calls), notices_before=LOAD(notice_creations);
    CHECK(tn_net_resolve((const uint8_t*)"overflow",8,7,30,0)==-9);
    CHECK(tn_net_resolve((const uint8_t*)"overflow",8,7,-1,(int64_t)(intptr_t)&preset)==-10);
    CHECK(LOAD(allocations)==baseline+20 && LOAD(peak_allocations)==baseline+20 && LOAD(thread_calls)==threads_before && LOAD(calls)==before);
    CHECK(LOAD(notices)==21 && LOAD(notice_creations)==notices_before);
    if(!strcmp(argv[1],"shutdown")) { puts("exit with four blocked workers and sixteen queued callers"); return 0; }
    request overflow[4]={0}; thread overflow_threads[4];
    for(int i=0;i<4;i++) { overflow[i].timeout=-1; start(&overflow_threads[i],caller,&overflow[i]); }
    /* Four queue removals admit four racing waiters, without a waiter resetting
       shared readiness and stranding its siblings. No resolver slot is released. */
    for(int i=4;i<8;i++) { STORE(r[i].token,1); join(t[i]); CHECK(r[i].result==-10); }
    await_value(&notice_creations,notices_before+4); await_value(&allocations,baseline+20);
    CHECK(LOAD(notices)==21 && LOAD(calls)==before);
    for(int i=0;i<4;i++) { STORE(r[i].token,1); join(t[i]); CHECK(r[i].result==-10); }
    CHECK(LOAD(allocations)==baseline+20); /* Abandonment cannot invent capacity. */
    for(int i=8;i<20;i++) { STORE(r[i].token,1); join(t[i]); CHECK(r[i].result==-10); }
    for(int i=0;i<4;i++) { STORE(overflow[i].token,1); join(overflow_threads[i]); CHECK(overflow[i].result==-10); }
    await_value(&allocations,baseline+4); CHECK(LOAD(calls)==before);
    CHECK(LOAD(notices)==5);
    CHECK(tn_net_resolve((const uint8_t*)"queued",6,7,30,0)==-9); CHECK(LOAD(calls)==before);
    STORE(release_lookup,1); await_value(&allocations,baseline); await_value(&native_results,0);
    results("many",37); CHECK(LOAD(allocations)==baseline && LOAD(native_results)==0);
    for(int i=0;i<100;i++) {
        request race={0}; thread th; race.timeout=-1;
        STORE(release_lookup,0); STORE(entered,0); start(&th,caller,&race); await_value(&entered,1);
        /* Both orders meet an already-active worker, never just a preset-token path. */
        if(i%2) { STORE(release_lookup,1); STORE(race.token,1); }
        else { STORE(race.token,1); STORE(release_lookup,1); }
        join(th); CHECK(race.result==-10 || race.result>0); if(race.result>0) tn_net_resolve_close(race.result);
        await_value(&allocations,baseline); await_value(&native_results,0);
    }
    await_value(&allocations,baseline); await_value(&native_results,0);
    CHECK(LOAD(notices)==1);
    puts("validation/mapping/all-results/pool/backpressure/abandonment/cleanup/race passed"); return 0;
}
