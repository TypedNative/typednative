/* Included only by NET_ASYNC_RUNTIME, after net.c/net_udp.c/net_split.c and async_io.h.
   No managed address survives a try call. Event leaves retain only native socket references. */
static int64_t tn_net_async_result(tn_async_io_result* out, int64_t value, int error) {
    out->value = value; out->code = error; return 1;
}
static int64_t tn_net_async_failure(tn_async_io_result* out, int error) {
    return tn_net_async_result(out, tn_net_fail(error), error);
}
static void tn_net_async_unref(tn_net* n) {
    if (n && __atomic_fetch_sub(&n->refs, 1, __ATOMIC_ACQ_REL) == 1) tn_net_dispose(n);
}
/* EventSelect is armed once per socket. Repeated selection would manufacture FD_WRITE
   notifications and make a read-only waiter spin. The zero-time readiness probe follows
   event acknowledgement, closing the acknowledgement/park race. */
static int tn_net_async_arm(tn_net* n) {
#ifdef _WIN32
    if (!n->async_armed) {
        if (WSAEventSelect(n->s, n->ev, FD_READ|FD_WRITE|FD_ACCEPT|FD_CONNECT|FD_CLOSE) != 0) return tn_net_err();
        n->async_armed = 1;
    }
    WSANETWORKEVENTS events;
    AcquireSRWLockExclusive(&n->io_lock);
    int error = WSAEnumNetworkEvents(n->s, n->ev, &events) != 0 ? tn_net_err() : 0;
    if (!error && n->split) {
        if ((events.lNetworkEvents & (FD_READ|FD_CLOSE)) && !WSASetEvent(n->read_event)) error=tn_net_err();
        if ((events.lNetworkEvents & (FD_WRITE|FD_CLOSE)) && !WSASetEvent(n->write_event) && !error) error=tn_net_err();
    }
    ReleaseSRWLockExclusive(&n->io_lock);
    return error;
#else
    (void)n; return 0;
#endif
}
static int tn_net_async_ready(tn_net* n, int mask, int* error) {
    *error = tn_net_async_arm(n); if (*error) return -1;
#ifdef _WIN32
    fd_set rd, wr, ex; struct timeval zero = {0,0};
    FD_ZERO(&rd); FD_ZERO(&wr); FD_ZERO(&ex);
    if (mask & 1) FD_SET(n->s,&rd);
    if (mask & 2) FD_SET(n->s,&wr);
    FD_SET(n->s,&ex);
    int rc = select(0,&rd,&wr,&ex,&zero);
    if (rc < 0) { *error=tn_net_err(); if (*error==TN_INTR) { *error=0; return 0; } return -1; }
    if (FD_ISSET(n->s,&ex)) return mask;
    return (FD_ISSET(n->s,&rd)?1:0)|(FD_ISSET(n->s,&wr)?2:0);
#else
    struct pollfd p = {n->s, (short)(((mask&1)?POLLIN:0)|((mask&2)?POLLOUT:0)),0};
    int rc = poll(&p,1,0);
    if (rc < 0) { *error=errno; if (*error==TN_INTR) { *error=0; return 0; } return -1; }
    if (p.revents & (POLLERR|POLLHUP|POLLNVAL)) return mask;
    return ((p.revents&POLLIN)?1:0)|((p.revents&POLLOUT)?2:0);
#endif
}
typedef struct {
    tn_net* net;
    tn_net* output;
    int mask, operation, started, output_ready;
    int64_t deadline, token, initial, initial_code;
    struct sockaddr_storage address;
    int address_len;
    uint8_t* fast_data;
    int fast_length, fast_accepted;
#ifdef _WIN32
    WSAOVERLAPPED ov;
    char addresses[2*(sizeof(struct sockaddr_storage)+16)];
#endif
} tn_net_async_state;
enum { TN_NET_ASYNC_READY, TN_NET_ASYNC_CONNECT, TN_NET_ASYNC_ACCEPT, TN_NET_ASYNC_UNIX_ACCEPT };
static void tn_net_async_destroy(void* state, int64_t mode) {
    tn_net_async_state* s = state;
#ifdef _WIN32
    if (s->started && s->output) {
        if (s->operation == TN_NET_ASYNC_ACCEPT) tn_net_cancel_overlapped(s->net->s, &s->ov);
#ifdef TN_NET_FAST_OPEN_WINDOWS
        if (s->operation == TN_NET_ASYNC_CONNECT && s->fast_data)
            tn_net_cancel_overlapped(s->output->s, &s->ov);
#endif
    }
#endif
    if (s->output && (mode != 2 || !s->output_ready)) tn_net_async_unref(s->output);
    tn_net_async_unref(s->net); free(s->fast_data); free(s);
}
static int64_t tn_net_async_try_accept(tn_net_async_state* s, tn_async_io_result* out, uintptr_t* waitable, int64_t* interest) {
    int error; int64_t result=0;
#ifdef _WIN32
    DWORD bytes=0, flags=0;
    if (!s->started) {
        GUID id=WSAID_ACCEPTEX; LPFN_ACCEPTEX accept_ex;
        struct sockaddr_storage local; int len=sizeof local;
        if (getsockname(s->net->s,(struct sockaddr*)&local,&len)!=0) return tn_net_async_failure(out,tn_net_err());
        if (WSAIoctl(s->net->s,SIO_GET_EXTENSION_FUNCTION_POINTER,&id,sizeof id,&accept_ex,sizeof accept_ex,&bytes,0,0)!=0)
            return tn_net_async_failure(out,tn_net_err());
        tn_sock sock=tn_net_socket(local.ss_family,SOCK_STREAM);
        if (sock==TN_BAD) return tn_net_async_failure(out,tn_net_err());
        s->output=tn_net_wrap(sock,&result);
        if (!s->output) return tn_net_async_result(out,result,tn_net_last);
        s->ov.hEvent=s->output->ev;
        if (!accept_ex(s->net->s,sock,s->addresses,0,sizeof s->addresses/2,sizeof s->addresses/2,&bytes,&s->ov)) {
            error=tn_net_err();
            if (error!=ERROR_IO_PENDING) return tn_net_async_failure(out,error);
            s->started=1;
        }
    }
    if (s->started && !WSAGetOverlappedResult(s->net->s,&s->ov,&bytes,FALSE,&flags)) {
        error=tn_net_err();
        if (error==WSA_IO_INCOMPLETE) { *waitable=(uintptr_t)s->output->ev; *interest=1; return 0; }
        s->started=0; return tn_net_async_failure(out,error);
    }
    s->started=0;
    if (setsockopt(s->output->s,SOL_SOCKET,SO_UPDATE_ACCEPT_CONTEXT,(const char*)&s->net->s,sizeof s->net->s)!=0)
        return tn_net_async_failure(out,tn_net_err());
#else
    tn_sock sock=accept4(s->net->s,0,0,SOCK_NONBLOCK|SOCK_CLOEXEC);
    if (sock==TN_BAD) {
        error=errno;
        if (error==TN_WOULD || error==TN_INTR) { *waitable=(uintptr_t)s->net->s; *interest=1; return 0; }
        return tn_net_async_failure(out,error);
    }
    s->output=tn_net_wrap(sock,&result);
    if (!s->output) return tn_net_async_result(out,result,tn_net_last);
#endif
    int one=1;
    if (setsockopt(s->output->s,IPPROTO_TCP,TCP_NODELAY,(const char*)&one,sizeof one)!=0) return tn_net_async_failure(out,tn_net_err());
    s->output_ready=1;
    return tn_net_async_result(out,(int64_t)(intptr_t)s->output,0);
}
static int64_t tn_net_async_unix_accept(tn_net_async_state* s, tn_async_io_result* out, uintptr_t* waitable, int64_t* interest) {
    int error=tn_net_async_arm(s->net);
    if (error) return tn_net_async_failure(out,error);
    tn_sock socket=tn_unix_accept_socket(s->net);
    if (socket==TN_BAD) {
        error=tn_net_err();
        if (error!=TN_WOULD && error!=TN_INTR) return tn_net_async_failure(out,error);
#ifdef _WIN32
        *waitable=(uintptr_t)s->net->ev;
#else
        *waitable=(uintptr_t)s->net->s;
#endif
        *interest=1; return 0;
    }
    int64_t result;
    s->output=tn_net_wrap(socket,&result);
    if (!s->output) return tn_net_async_result(out,result,tn_net_last);
    s->output_ready=1;
    return tn_net_async_result(out,(int64_t)(intptr_t)s->output,0);
}

#ifdef TN_NET_FAST_OPEN_WINDOWS
static int64_t tn_net_async_try_fast_open(tn_net_async_state* s, tn_async_io_result* out,
                                          uintptr_t* waitable, int64_t* interest) {
    DWORD bytes = 0, flags = 0;
    if (!s->started) {
        tn_sock sock = tn_net_socket(s->address.ss_family, SOCK_STREAM);
        if (sock == TN_BAD) return tn_net_async_failure(out, tn_net_err());
        int64_t result = 0;
        s->output = tn_net_wrap(sock, &result);
        if (!s->output) return tn_net_async_result(out, result, tn_net_last);
        int error = tn_net_fast_open_windows_begin(s->output, &s->address, s->address_len,
                                                    s->fast_data, (DWORD)s->fast_length, &s->ov, &bytes);
        if (error == WSA_IO_PENDING) s->started = 1;
        else if (error) return tn_net_async_failure(out, error);
    }
    if (s->started && !WSAGetOverlappedResult(s->output->s, &s->ov, &bytes, FALSE, &flags)) {
        int error = tn_net_err();
        if (error == WSA_IO_INCOMPLETE) {
            *waitable = (uintptr_t)s->output->ev;
            *interest = 2;
            return 0;
        }
        s->started = 0;
        return tn_net_async_failure(out, error);
    }
    s->started = 0;
    int error = tn_net_fast_open_windows_finish(s->output);
    if (error) return tn_net_async_failure(out, error);
    s->output_ready = 1;
    return tn_net_async_result(out, (int64_t)(intptr_t)s->output, bytes);
}
#endif

static int64_t tn_net_async_probe(void* state, tn_async_io_result* out, uintptr_t* waitable, int64_t* interest) {
    tn_net_async_state* s=state; int error, ready;
    if (s->initial<0) return tn_net_async_result(out,s->initial,s->initial_code);
    int stopped=tn_net_stopped(s->deadline,s->token);
    if (stopped) return tn_net_async_result(out,-stopped,0);
    if (s->operation==TN_NET_ASYNC_ACCEPT) return tn_net_async_try_accept(s,out,waitable,interest);
    if (s->operation==TN_NET_ASYNC_UNIX_ACCEPT) return tn_net_async_unix_accept(s,out,waitable,interest);
#ifdef TN_NET_FAST_OPEN_WINDOWS
    if (s->fast_data) return tn_net_async_try_fast_open(s, out, waitable, interest);
#endif
    if (s->operation==TN_NET_ASYNC_CONNECT && !s->started) {
        tn_sock sock=tn_net_socket(s->address.ss_family,SOCK_STREAM); int64_t result=0;
        if (sock==TN_BAD) return tn_net_async_failure(out,tn_net_err());
        s->output=tn_net_wrap(sock,&result);
        if (!s->output) return tn_net_async_result(out,result,tn_net_last);
        s->started=1;
#ifdef _WIN32
        if (s->address.ss_family==AF_UNIX && WSAEventSelect(sock,s->output->ev,FD_CONNECT)!=0)
            return tn_net_async_failure(out,tn_net_err());
#endif
        int result_code;
#ifdef TN_NET_FAST_OPEN_LINUX
        if (s->fast_data)
            result_code = tn_net_fast_open_begin(sock, &s->address, s->address_len,
                                                 s->fast_data, (size_t)s->fast_length, &s->fast_accepted);
        else
#endif
        result_code = connect(sock,(struct sockaddr*)&s->address,s->address_len);
        if (result_code==0) goto connected;
        error=tn_net_err();
#ifdef _WIN32
        if (error!=WSAEWOULDBLOCK && error!=WSAEINPROGRESS && error!=WSAEINTR) return tn_net_async_failure(out,error);
#else
        if (error!=EINPROGRESS && error!=EINTR) return tn_net_async_failure(out,error);
#endif
    }
    tn_net* n=s->operation==TN_NET_ASYNC_CONNECT?s->output:s->net;
#ifdef _WIN32
    if (s->operation==TN_NET_ASYNC_CONNECT && s->address.ss_family==AF_UNIX) {
        DWORD wait=WaitForSingleObject(n->ev,0);
        if (wait==WAIT_FAILED) return tn_net_async_failure(out,(int)GetLastError());
        if (wait==WAIT_OBJECT_0) {
            ready=tn_happy_complete(n);
            if (ready<0) return tn_net_async_result(out,ready,tn_net_last);
            if (ready) goto connected;
        }
        *waitable=(uintptr_t)n->ev; *interest=2; return 0;
    }
#endif
    ready=tn_net_async_ready(n,s->mask,&error);
    if (ready<0) return tn_net_async_failure(out,error);
    if (ready) {
        if (s->operation==TN_NET_ASYNC_READY) return tn_net_async_result(out,ready,0);
        int value=0;
#ifdef _WIN32
        int len=sizeof value;
#else
        socklen_t len=sizeof value;
#endif
        if (getsockopt(n->s,SOL_SOCKET,SO_ERROR,(char*)&value,&len)!=0) return tn_net_async_failure(out,tn_net_err());
        if (value) return tn_net_async_failure(out,value);
connected: ;
        int one=1;
        if (s->address.ss_family!=AF_UNIX &&
            setsockopt(s->output->s,IPPROTO_TCP,TCP_NODELAY,(const char*)&one,sizeof one)!=0)
            return tn_net_async_failure(out,tn_net_err());
#ifdef _WIN32
        if (s->address.ss_family==AF_UNIX &&
            (WSAEventSelect(s->output->s,s->output->ev,0)!=0 || !WSAResetEvent(s->output->ev)))
            return tn_net_async_failure(out,tn_net_err());
#endif
        s->output_ready=1;
        return tn_net_async_result(out,(int64_t)(intptr_t)s->output,s->fast_accepted);
    }
#ifdef _WIN32
    *waitable=(uintptr_t)n->ev;
#else
    *waitable=(uintptr_t)n->s;
#endif
    *interest=s->mask; return 0;
}
static uintptr_t tn_net_async_new(tn_net_async_state* s, int64_t deadline, int64_t token) {
    if (!s) return 0;
    s->deadline=deadline; s->token=token;
    tn_async_io_spec spec={deadline,token,tn_net_async_probe,tn_net_async_destroy};
    return tn_async_io_new(&spec,s);
}
uintptr_t tn_net_async_ready_task(int64_t h,int64_t mask,int64_t deadline,int64_t token) {
    tn_net_async_state* s=calloc(1,sizeof *s); if (!s) return 0;
    s->mask=(int)mask;
    if (!h || mask<1 || mask>3) s->initial=-NE_INVALID;
    else { s->net=(tn_net*)(intptr_t)h; __atomic_fetch_add(&s->net->refs,1,__ATOMIC_RELAXED); }
    return tn_net_async_new(s,deadline,token);
}
static uintptr_t tn_net_async_accept_kind(int64_t h,int64_t deadline,int64_t token,int operation) {
    tn_net_async_state* s=calloc(1,sizeof *s); if (!s) return 0;
    s->operation=operation;
    if (!h) s->initial=-NE_STATE;
    else { s->net=(tn_net*)(intptr_t)h; __atomic_fetch_add(&s->net->refs,1,__ATOMIC_RELAXED); }
    return tn_net_async_new(s,deadline,token);
}
uintptr_t tn_net_async_accept_task(int64_t h,int64_t deadline,int64_t token) {
    return tn_net_async_accept_kind(h,deadline,token,TN_NET_ASYNC_ACCEPT);
}
uintptr_t tn_net_async_unix_accept_task(int64_t h,int64_t deadline,int64_t token) {
    return tn_net_async_accept_kind(h,deadline,token,TN_NET_ASYNC_UNIX_ACCEPT);
}
uintptr_t tn_net_async_unix_connect_task(const uint8_t* path,int64_t length,int64_t deadline,int64_t token) {
    tn_net_async_state* s=calloc(1,sizeof *s); if (!s) return 0;
    s->operation=TN_NET_ASYNC_CONNECT; s->mask=2;
    tn_unix_call name={0};
    if (!tn_unix_path(&name,path,length)) s->initial=-NE_INVALID;
    else {
        memcpy(&s->address,&name.address,sizeof name.address);
        s->address_len=name.address_len;
        s->initial=tn_net_init();
        if (s->initial<0) s->initial_code=tn_net_last;
    }
    return tn_net_async_new(s,deadline,token);
}
uintptr_t tn_net_async_connect_task(const uint8_t* address,int64_t family,int64_t port,int64_t scope,int64_t deadline,int64_t token) {
    tn_net_async_state* s=calloc(1,sizeof *s); if (!s) return 0;
    s->operation=TN_NET_ASYNC_CONNECT; s->mask=2;
    s->initial=tn_net_init();
    if (s->initial<0) s->initial_code=tn_net_last;
    if (!s->initial && (!address || port<0 || port>65535 || scope<0 || scope>UINT32_MAX || !tn_net_sockaddr(address,family,port,scope,&s->address,&s->address_len))) s->initial=-NE_INVALID;
    return tn_net_async_new(s,deadline,token);
}
uintptr_t tn_net_async_connect_fast_open_task(const uint8_t* address, int64_t family, int64_t port, int64_t scope,
                                              const uint8_t* data, int64_t length, int64_t deadline, int64_t token) {
    tn_net_async_state* s = calloc(1, sizeof *s);
    if (!s) return 0;
    s->operation = TN_NET_ASYNC_CONNECT; s->mask = 2;
    int stop = tn_net_stopped(deadline, token);
    if (stop) s->initial = -stop;
    else if (!address || !data || length <= 0 || port < 0 || port > 65535 || scope < 0 || scope > UINT32_MAX ||
             !tn_net_sockaddr(address, family, port, scope, &s->address, &s->address_len)) s->initial = -NE_INVALID;
#if !defined(TN_NET_FAST_OPEN_LINUX) && !defined(TN_NET_FAST_OPEN_WINDOWS)
    else s->initial = -NE_UNSUPPORTED;
#else
    else if ((s->initial = tn_net_init()) < 0) s->initial_code = tn_net_last;
    else {
        s->fast_length = length > TN_NET_SEND_CAP ? TN_NET_SEND_CAP : (int)length;
        s->fast_data = malloc((size_t)s->fast_length);
        if (!s->fast_data) { s->initial = -NE_OTHER; s->initial_code = ENOMEM; }
        else memcpy(s->fast_data, data, (size_t)s->fast_length);
    }
#endif
    return tn_net_async_new(s, deadline, token);
}

int64_t tn_net_async_try_read(int64_t h,uint8_t* data,int64_t length,int64_t deadline,int64_t token,tn_async_io_result* out) {
    if (!h || length<0 || (length && !data)) return tn_net_async_result(out,-NE_INVALID,0);
    if (!length) return tn_net_async_result(out,0,0);
    int stop=tn_net_stopped(deadline,token); if (stop) return tn_net_async_result(out,-stop,0);
    int error; int count=tn_net_receive((tn_net*)(intptr_t)h,data,length>INT_MAX?INT_MAX:(int)length,&error);
    if (count>=0) return tn_net_async_result(out,count,0);
    if (error==TN_WOULD || error==TN_INTR) return 0;
    return tn_net_async_failure(out,error);
}
int64_t tn_net_async_try_write(int64_t h,const uint8_t* data,int64_t length,int64_t deadline,int64_t token,tn_async_io_result* out) {
    if (!h || length<0 || (length && !data)) return tn_net_async_result(out,-NE_INVALID,0);
    if (!length) return tn_net_async_result(out,0,0);
    int stop=tn_net_stopped(deadline,token); if (stop) return tn_net_async_result(out,-stop,0);
    int error; int count=tn_net_send((tn_net*)(intptr_t)h,data,length>TN_NET_SEND_CAP?TN_NET_SEND_CAP:(int)length,&error);
    if (count>=0) return tn_net_async_result(out,count,0);
    if (error==TN_WOULD || error==TN_INTR) return 0;
    return tn_net_async_failure(out,error);
}
int64_t tn_net_async_try_udp_send(int64_t h,const uint8_t* data,int64_t length,const uint8_t* address,int64_t family,int64_t port,int64_t scope,int64_t deadline,int64_t token,tn_async_io_result* out) {
    struct sockaddr_storage dest,local; int len=0;
    if (!h || length<0 || (length && !data) || !address || port<0 || port>65535 || scope<0 || scope>UINT32_MAX) return tn_net_async_result(out,-NE_INVALID,0);
    if (length>INT_MAX) return tn_net_async_result(out,-NE_TOOBIG,0);
    if (!tn_net_sockaddr(address,family,port,scope,&dest,&len)) return tn_net_async_result(out,-NE_INVALID,0);
    tn_net* n=(tn_net*)(intptr_t)h;
#ifdef _WIN32
    int size=sizeof local;
#else
    socklen_t size=sizeof local;
#endif
    if (getsockname(n->s,(struct sockaddr*)&local,&size)!=0) return tn_net_async_failure(out,tn_net_err());
    if (local.ss_family!=dest.ss_family) return tn_net_async_result(out,-NE_INVALID,0);
    int stop=tn_net_stopped(deadline,token); if (stop) return tn_net_async_result(out,-stop,0);
    char empty=0; int64_t count=sendto(n->s,data?(const char*)data:&empty,(int)length,0,(struct sockaddr*)&dest,len);
    if (count>=0) return tn_net_async_result(out,count==length?count:-NE_TOOBIG,0);
    int error=tn_net_err(); if (error==TN_WOULD || error==TN_INTR) return 0;
    return tn_net_async_failure(out,error);
}
int64_t tn_net_async_try_udp_recv_packet(int64_t h, uint8_t* data, int64_t length, uint8_t* from, uint8_t* info,
                                         int64_t deadline, int64_t token, tn_async_io_result* out) {
    if (!h || length < 0 || (length && !data) || !from || !info) return tn_net_async_result(out, -NE_INVALID, 0);
    if (length > INT_MAX) return tn_net_async_result(out, -NE_TOOBIG, 0);
    int stop = tn_net_stopped(deadline, token);
    if (stop) return tn_net_async_result(out, -stop, 0);
    int error = 0;
    int64_t result = tn_udp_recv_packet_once((tn_net*)(intptr_t)h, data, (int)length, from, info, &error);
    if (!error) return tn_net_async_result(out, result, 0);
    if (error == TN_WOULD || error == TN_INTR) return 0;
    return tn_net_async_failure(out, error);
}

int64_t tn_net_async_try_udp_recv(int64_t h,uint8_t* data,int64_t length,uint8_t* from,int64_t deadline,int64_t token,tn_async_io_result* out) {
    if (!h || length<0 || (length && !data) || !from) return tn_net_async_result(out,-NE_INVALID,0);
    if (length>INT_MAX) return tn_net_async_result(out,-NE_TOOBIG,0);
    int stop=tn_net_stopped(deadline,token); if (stop) return tn_net_async_result(out,-stop,0);
    tn_net* n=(tn_net*)(intptr_t)h; struct sockaddr_storage address; char empty=0; int64_t count;
#ifdef _WIN32
    int len=sizeof address;
    count=recvfrom(n->s,data?(char*)data:&empty,(int)length,0,(struct sockaddr*)&address,&len);
#else
    struct iovec io={data?data:(uint8_t*)&empty,(size_t)length}; struct msghdr msg;
    memset(&msg,0,sizeof msg); msg.msg_name=&address; msg.msg_namelen=sizeof address; msg.msg_iov=&io; msg.msg_iovlen=1;
    count=recvmsg(n->s,&msg,0);
    if (count>=0 && (msg.msg_flags&MSG_TRUNC)) return tn_net_async_result(out,-NE_TOOBIG,0);
#endif
    if (count>=0) {
        int64_t family=tn_udp_address(&address,from);
        if (family<0) return tn_net_async_result(out,family,0);
        from[18]=(uint8_t)family; return tn_net_async_result(out,count,0);
    }
    int error=tn_net_err(); if (error==TN_WOULD || error==TN_INTR) return 0;
    return tn_net_async_failure(out,error);
}
