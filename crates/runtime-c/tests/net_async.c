// The Linux clang shim may choose a release profile which defines NDEBUG.
// These assertions execute the conformance operations as well as checking them.
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <stdio.h>
#ifdef TN_NET_ASYNC_REAL_CORE
extern int64_t tn_net_listen(const uint8_t*,int64_t,int64_t,int64_t,int64_t);
extern int64_t tn_net_connect(const uint8_t*,int64_t,int64_t,int64_t,int64_t,int64_t);
extern int64_t tn_net_accept(int64_t,int64_t,int64_t);
extern int64_t tn_net_addr(int64_t,int64_t,uint8_t*);
extern int64_t tn_net_close(int64_t);
extern int64_t tn_net_udp_bind(const uint8_t*,int64_t,int64_t,int64_t,int64_t);
extern int64_t tn_net_udp_send(int64_t,const uint8_t*,int64_t,const uint8_t*,int64_t,int64_t,int64_t,int64_t,int64_t);
extern uintptr_t tn_net_async_ready_task(int64_t,int64_t,int64_t,int64_t);
extern uintptr_t tn_net_async_connect_task(const uint8_t*,int64_t,int64_t,int64_t,int64_t,int64_t);
extern uintptr_t tn_net_async_accept_task(int64_t,int64_t,int64_t);
extern uintptr_t tn_net_async_happy_connect_task(const uint8_t*,int64_t,int64_t,int64_t);
extern int64_t tn_net_read(int64_t,uint8_t*,int64_t,int64_t,int64_t);

typedef struct {
    uintptr_t sources[2];
    int64_t wake, probes;
} grouped_wait;
static int64_t probe_group(void* state,tn_async_io_result* out,tn_async_io_watch_set* set) {
    grouped_wait* g=state;
    ++g->probes;
    if (tn_clock_monotonic_ns()>=g->wake) { out->value=3; return 1; }
    set->wake_ns=g->wake; set->events=1;
    for (int i=0;i<2;i++) {
        tn_async_io_leaf* source=tn_async_data(g->sources[i]);
        uintptr_t handle=0; int64_t events=0;
        if (source->spec.probe(source->state,out,&handle,&events)) {
            if (out->value>0) out->value=i+1;
            return 1;
        }
        set->handles[set->count++]=handle;
    }
    return 0;
}
static void abandon_group(void* state,int64_t mode) { (void)state; (void)mode; }
static void test_group(int64_t sender,const uint8_t* address) {
    const tn_async_io_spec spec={-1,0,NULL,abandon_group};
    int64_t left=tn_net_udp_bind(address,4,0,0,0), right=tn_net_udp_bind(address,4,0,0,0);
    assert(left>0 && right>0);
    grouped_wait g={{tn_net_async_ready_task(left,1,-1,0),tn_net_async_ready_task(right,1,-1,0)},0,0};
    g.wake=tn_clock_monotonic_ns()+2000000000;
    uintptr_t task=tn_async_io_new_group(&spec,&g,probe_group);
    assert(tn_async_step(task)==0);
    uint8_t bound[24], byte=1;
    assert(tn_net_addr(right,0,bound)==4);
    assert(tn_net_udp_send(sender,&byte,1,address,4,bound[16]|bound[17]<<8,0,1000,0)==1);
    tn_async_run(task);
    assert(((tn_async_io_result*)tn_async_take(task))->value==2);
    tn_async_release(task);

    g.wake=tn_clock_monotonic_ns()+90000000; g.probes=0;
    tn_async_release(g.sources[1]); tn_net_close(right);
    right=tn_net_udp_bind(address,4,0,0,0); assert(right>0);
    g.sources[1]=tn_net_async_ready_task(right,1,-1,0);
    task=tn_async_io_new_group(&spec,&g,probe_group);
    assert(tn_async_step(task)==0);
    tn_async_run(task);
    assert(((tn_async_io_result*)tn_async_take(task))->value==3 && g.probes<40);
    tn_async_release(task);
    g.wake=tn_clock_monotonic_ns()+2000000000;
    task=tn_async_io_new_group(&spec,&g,probe_group);
    assert(tn_async_step(task)==0); tn_async_release(task);
    tn_async_release(g.sources[0]); tn_async_release(g.sources[1]);
    tn_net_close(left); tn_net_close(right);
}
#ifdef _WIN32
extern int64_t tn_net_listen_options(const uint8_t*,int64_t,int64_t,int64_t,int64_t,int64_t);
extern uintptr_t tn_net_async_connect_fast_open_task(const uint8_t*, int64_t, int64_t, int64_t,
                                                     const uint8_t*, int64_t, int64_t, int64_t);
static void test_fast_open_ownership(const uint8_t* address) {
    int64_t listener = tn_net_listen_options(address, 4, 0, 0, 4, 4);
    assert(listener > 0);
    uint8_t record[24], payload = 42, received = 0;
    assert(tn_net_addr(listener, 0, record) == 4);
    int port = record[16] | record[17] << 8;

    uintptr_t task = tn_net_async_connect_fast_open_task(address, 4, port, 0, &payload, 1, -1, 0);
    tn_async_release(task);
    assert(tn_net_accept(listener, 20, 0) == -9);

    task = tn_net_async_connect_fast_open_task(address, 4, port, 0, &payload, 1, -1, 0);
    (void)tn_async_step(task);
    tn_async_release(task); /* The in-flight request or the untaken socket still belongs to the task. */
    assert(!tn_async_io_pending());
    int64_t abandoned = tn_net_accept(listener, 30, 0);
    if (abandoned > 0) {
        int64_t count = tn_net_read(abandoned, &received, 1, 1000, 0);
        if (count == 1) count = tn_net_read(abandoned, &received, 1, 1000, 0);
        assert(count == 0 || count == -6 || count == -7);
        tn_net_close(abandoned);
    } else assert(abandoned == -9);
    tn_net_close(listener);
}
#endif
static tn_async_io_probe socket_probe;
static int probe_count;
static int64_t counted_probe(void* s,tn_async_io_result* r,uintptr_t* w,int64_t* e) {
    probe_count++; return socket_probe(s,r,w,e);
}
int main(void) {
#ifndef TN_NO_GC
    int stack_bottom=0; tn_gc_init(&stack_bottom);
#endif
    uint8_t address[16]={127,0,0,1}, record[24], byte=7;
    int64_t sender=tn_net_udp_bind(address,4,0,0,0); assert(sender>0);
    uintptr_t waits[96]; int64_t sockets[96];
    for (int i=0;i<96;i++) {
        sockets[i]=tn_net_udp_bind(address,4,0,0,0); assert(sockets[i]>0);
        waits[i]=tn_net_async_ready_task(sockets[i],1,tn_clock_monotonic_ns()+3000000000,0);
        assert(tn_async_step(waits[i])==0);
    }
    for (int i=95;i>=0;i--) {
        assert(tn_net_addr(sockets[i],0,record)==4); int port=record[16]|record[17]<<8;
        assert(tn_net_udp_send(sender,&byte,1,address,4,port,0,1000,0)==1);
    }
    for (int i=0;i<96;i++) {
        tn_async_run(waits[i]); tn_async_io_result r=*(tn_async_io_result*)tn_async_take(waits[i]);
        assert(r.value==1); tn_async_release(waits[i]); tn_net_close(sockets[i]);
    }
    test_group(sender,address);
#ifdef _WIN32
    test_fast_open_ownership(address);
#endif
    // A stale initial writable notification must not spin a read-only idle leaf.
    int64_t listener=tn_net_listen(address,4,0,0,8); assert(listener>0);
    assert(tn_net_addr(listener,0,record)==4); int port=record[16]|record[17]<<8;
    int64_t client=tn_net_connect(address,4,port,0,1000,0); assert(client>0);
    int64_t server=tn_net_accept(listener,1000,0); assert(server>0);
    uintptr_t idle=tn_net_async_ready_task(server,1,tn_clock_monotonic_ns()+120000000,0);
    tn_async_io_leaf* leaf=tn_async_data(idle); socket_probe=leaf->spec.probe; leaf->spec.probe=counted_probe;
    tn_async_run(idle); tn_async_io_result r=*(tn_async_io_result*)tn_async_take(idle);
    assert(r.value==-9 && probe_count<40); tn_async_release(idle);
    // Pending disposal drains core registrations before closing the native source.
    idle=tn_net_async_ready_task(server,1,-1,0); assert(tn_async_step(idle)==0); tn_async_release(idle);
    // Both accepting and connecting outputs are native owners until taken.
    uintptr_t accept_task=tn_net_async_accept_task(listener,-1,0); assert(tn_async_step(accept_task)==0);
    uintptr_t connect_task=tn_net_async_connect_task(address,4,port,0,-1,0);
    tn_async_run(connect_task); r=*(tn_async_io_result*)tn_async_take(connect_task); assert(r.value>0);
    int64_t connected=r.value; tn_async_release(connect_task);
    tn_async_run(accept_task); r=*(tn_async_io_result*)tn_async_take(accept_task); assert(r.value>0);
    int64_t accepted=r.value; tn_async_release(accept_task);
    tn_net_close(connected); tn_net_close(accepted);
    uint8_t candidate[24]={127,0,0,1};
    candidate[16]=(uint8_t)port; candidate[17]=(uint8_t)(port>>8); candidate[18]=4;
    uintptr_t dial=tn_net_async_happy_connect_task(candidate,1,-1,0);
    tn_async_release(dial); /* cold abandonment must not enqueue an incoming connection */
    assert(tn_net_accept(listener,20,0)==-9);
    dial=tn_net_async_happy_connect_task(candidate,1,-1,0);
    tn_async_run(dial);
    assert(((tn_async_io_leaf*)tn_async_data(dial))->result.value>0);
    accepted=tn_net_accept(listener,1000,0); assert(accepted>0);
    tn_async_release(dial); /* settled but untaken: task still owns the winner */
    assert(tn_net_read(accepted,&byte,1,1000,0)==0);
    tn_net_close(accepted);
    tn_net_close(server); tn_net_close(client); tn_net_close(listener); tn_net_close(sender);
    assert(!tn_async_io_pending());
#ifdef TN_NO_GC
    assert(tn_alloc_count()==tn_free_count());
#endif
    puts("socket event core=ok"); return 0;
}
#else
#ifdef _WIN32
#include <windows.h>
#else
#include <time.h>
#endif
void tn_gc_blocking_call(void (*fn)(void*), void* p) { fn(p); }
int64_t tn_cancel_wait_handle(int64_t t) { (void)t; return 0; }
int64_t tn_cancel_is_set(int64_t t) { return t == 1; }
int64_t tn_clock_monotonic_ns(void) {
#ifdef _WIN32
    return (int64_t)GetTickCount64() * 1000000;
#else
    struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (int64_t)t.tv_sec*1000000000+t.tv_nsec;
#endif
}
typedef struct { tn_async_io_spec spec; void* state; } leaf;
uintptr_t tn_async_io_new(const tn_async_io_spec* spec, void* state) {
    leaf* l = malloc(sizeof *l); assert(l); l->spec = *spec; l->state = state; return (uintptr_t)l;
}
static int probe(uintptr_t h, tn_async_io_result* out) {
    leaf* l = (leaf*)h; uintptr_t w = 0; int64_t interest = 0;
    int r = (int)l->spec.probe(l->state, out, &w, &interest);
    if (!r) { assert(w); assert(interest == 1 || interest == 2 || interest == 3); }
    return r;
}
static void dispose(uintptr_t h, int mode) { leaf* l=(leaf*)h; l->spec.destroy(l->state, mode); free(l); }
static void finish(uintptr_t h, tn_async_io_result* out) {
    leaf* l=(leaf*)h;
    for (int i=0;i<16;i++) {
        uintptr_t waitable=0; int64_t interest=0;
        if (l->spec.probe(l->state,out,&waitable,&interest)) return;
#ifdef _WIN32
        DWORD waited=WaitForSingleObject((HANDLE)waitable,5000);
        if (waited!=WAIT_OBJECT_0) fprintf(stderr,"wait failure: operation=%d, deadline=%lld, started=%d\n",((tn_net_async_state*)l->state)->operation,(long long)l->spec.deadline_ns,((tn_net_async_state*)l->state)->started);
        assert(waited==WAIT_OBJECT_0);
#else
        struct pollfd p={(int)waitable,(short)(((interest&1)?POLLIN:0)|((interest&2)?POLLOUT:0)),0};
        assert(poll(&p,1,5000)>0);
#endif
    }
    assert(!"socket task failed to settle after notifications");
}
extern int64_t tn_net_async_try_read(int64_t,uint8_t*,int64_t,int64_t,int64_t,tn_async_io_result*);
int main(void) {
    uint8_t addr[16] = {127,0,0,1}, record[24], byte = 9;
    tn_async_io_result r;
    int64_t listener = tn_net_listen(addr,4,0,0,8); assert(listener > 0);
    assert(tn_net_addr(listener,0,record)==4);
    int port = record[16] | record[17]<<8;
    int64_t client = tn_net_connect(addr,4,port,0,1000,0); assert(client > 0);
    int64_t server = tn_net_accept(listener,1000,0); assert(server > 0);
    assert(tn_net_async_try_read(server,&byte,1,-1,0,&r)==0);
    uintptr_t silent=tn_net_async_ready_task(server,1,-1,0);
    assert(!probe(silent,&r));
    assert(tn_net_async_try_write(client,&byte,1,-1,0,&r)==1 && r.value==1);
    assert(probe(silent,&r) && r.value==1);
    dispose(silent,2);
    assert(tn_net_async_try_read(server,&byte,1,-1,0,&r)==1 && r.value==1 && byte==9);
    silent=tn_net_async_ready_task(server,1,-1,0); assert(!probe(silent,&r)); dispose(silent,0);
    assert(tn_net_async_try_read(server,&byte,1,-1,1,&r)==1 && r.value==-NE_CANCELLED);
    assert(tn_net_async_try_read(server,&byte,1,0,0,&r)==1 && r.value==-NE_TIMEDOUT);
    assert(tn_net_split(server)==0);
    uintptr_t reading=tn_net_async_ready_task(server,1,-1,0);
    uintptr_t writing=tn_net_async_ready_task(server,2,-1,0);
    assert(!probe(reading,&r)); assert(probe(writing,&r) && r.value==2);
    assert(tn_net_async_try_write(server,&byte,1,-1,0,&r)==1 && r.value==1);
    assert(tn_net_async_try_read(client,&byte,1,-1,0,&r)==1 && r.value==1);
    assert(tn_net_async_try_write(client,&byte,1,-1,0,&r)==1 && r.value==1);
    assert(probe(reading,&r));
    dispose(reading,2); dispose(writing,2);
    tn_net_close_half(server,0); tn_net_close_half(server,1);
    server=0;
    int64_t udp=tn_net_udp_bind(addr,4,0,0,0), sender=tn_net_udp_bind(addr,4,0,0,0);
    assert(udp>0 && sender>0); assert(tn_net_addr(udp,0,record)==4);
    int udp_port=record[16]|record[17]<<8;
    assert(tn_net_async_try_udp_recv(udp,0,0,record,-1,0,&r)==0);
    assert(tn_net_async_try_udp_send(sender,0,0,addr,4,udp_port,0,-1,0,&r)==1 && r.value==0);
    assert(tn_net_wait((tn_net*)(intptr_t)udp,TN_RD,tn_net_deadline(1000),0)==0);
    assert(tn_net_async_try_udp_recv(udp,0,0,record,-1,0,&r)==1 && r.value==0 && record[18]==4);
    assert(tn_net_async_try_udp_send(sender,&byte,1,addr,4,udp_port,0,-1,0,&r)==1 && r.value==1);
    assert(tn_net_wait((tn_net*)(intptr_t)udp,TN_RD,tn_net_deadline(1000),0)==0);
    assert(tn_net_async_try_udp_recv(udp,0,0,record,-1,0,&r)==1 && r.value==-NE_TOOBIG);
    tn_net_close(udp); tn_net_close(sender);
    // A pending accept may be abandoned before or after the request is submitted.
    uintptr_t accepting=tn_net_async_accept_task(listener,-1,0); assert(!probe(accepting,&r)); dispose(accepting,0);
    uintptr_t connecting=tn_net_async_connect_task(addr,4,port,0,-1,0);
    finish(connecting,&r);
    assert(r.value>0); int64_t new_client=r.value; dispose(connecting,2);
    accepting=tn_net_async_accept_task(listener,-1,0);
    finish(accepting,&r);
    assert(r.value>0);
    tn_sock accepted=((tn_net*)(intptr_t)r.value)->s;
    dispose(accepting,1);
    // Ready-but-untaken accepted output is closed.
#ifdef _WIN32
    int kind=0, size=sizeof kind; assert(getsockopt(accepted,SOL_SOCKET,SO_TYPE,(char*)&kind,&size)!=0);
#else
    assert(fcntl(accepted,F_GETFD)==-1 && errno==EBADF);
#endif
    tn_net_close(new_client);
    // More than64 independent registrations have distinct live native event sources.
    uintptr_t many[96]; int64_t sockets[96];
    for (int i=0;i<96;i++) { sockets[i]=tn_net_udp_bind(addr,4,0,0,0); assert(sockets[i]>0); many[i]=tn_net_async_ready_task(sockets[i],1,-1,0); assert(!probe(many[i],&r)); }
    for (int i=0;i<96;i++) { dispose(many[i],0); tn_net_close(sockets[i]); }
    tn_net_close(client); tn_net_close(listener);
    connecting=tn_net_async_connect_task(addr,4,port,0,tn_net_deadline(5000),0);
    finish(connecting,&r); assert(r.value==-NE_REFUSED && r.code!=0);
    tn_net_async_state* failed=((leaf*)connecting)->state;
    tn_sock provisional=failed->output->s;
    dispose(connecting,2);
#ifdef _WIN32
    kind=0; size=sizeof kind; assert(getsockopt(provisional,SOL_SOCKET,SO_TYPE,(char*)&kind,&size)!=0);
#else
    assert(fcntl(provisional,F_GETFD)==-1 && errno==EBADF);
#endif
    puts("net_async=ok"); return 0;
}
#endif
