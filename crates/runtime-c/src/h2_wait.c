/* A one-shot latch is independent of socket readiness: a sibling may have
 * consumed the network event but left our response in the session buffer. */
static int64_t tn_h2_cancel_source(int64_t token) {
    if (!token || tn_cancel_wait_handle(token)) return token;
    if (!tn_cancel_observe(token)) return 0;
    tn_cancel_token *t=(tn_cancel_token *)(intptr_t)token;
    return __atomic_load_n(&t->observer,__ATOMIC_SEQ_CST);
}

typedef struct {
    tn_pool_wait_leaf wait;
    uintptr_t socket;
    int interest;
} tn_h2_leaf;

static int64_t tn_h2_probe(void *arg,tn_async_io_result *out,tn_async_io_watch_set *set) {
    tn_h2_leaf *s=arg;
    if (tn_cancel_is_set(s->wait.signal)) { out->value=1; return 1; }
    set->events=1;
    set->handles[set->count++]=(uintptr_t)tn_cancel_wait_handle(s->wait.signal);
    if (!s->interest) return 0;
#ifdef _WIN32
    DWORD ready=WaitForSingleObject((HANDLE)s->socket,0);
    if (ready!=WAIT_TIMEOUT) { out->value=ready==WAIT_FAILED ? -99 : 1; return 1; }
#elif defined(__unix__) || defined(__APPLE__)
    struct pollfd fd={(int)s->socket,s->interest==2 ? POLLOUT : POLLIN,0};
    int n=poll(&fd,1,0);
    if (n>0 || (n<0 && errno!=EINTR)) { out->value=n<0 ? -99 : 1; return 1; }
#endif
    set->handles[set->count++]=s->socket;
    if (s->interest==2) set->write_mask=2; /* only the socket is writable */
    return 0;
}

uintptr_t tn_h2_event_task(uintptr_t handle,int64_t deadline,int64_t token) {
    tn_h2_event *e=(tn_h2_event *)handle;
    int64_t cancel=tn_h2_cancel_source(token);
    if (!e || (token && !cancel)) return 0;
    tn_h2_leaf *s=malloc(sizeof *s);
    if (!s) return 0;
    s->wait.signal=tn_cancel_clone(e->signal);
    s->wait.cancellation=tn_cancel_clone(cancel);
    s->socket=e->socket;
    s->interest=e->interest;
    tn_async_io_spec spec={deadline,cancel,NULL,tn_pool_wait_destroy};
    return tn_async_io_new_group(&spec,s,tn_h2_probe);
}

int64_t tn_h2_event_sync(uintptr_t handle,int64_t deadline,int64_t token) {
#if defined(_WIN32) || defined(__linux__) || defined(__APPLE__)
    tn_h2_event *e=(tn_h2_event *)handle;
    int64_t cancel=tn_h2_cancel_source(token);
    if (!e || (token && !cancel)) return -99;
    tn_pool_wait_blocking state={e->signal,cancel,deadline,-99,e->socket,e->interest};
    tn_gc_blocking_call(tn_pool_wait_block,&state);
    return state.result;
#else
    (void)handle; (void)deadline; (void)token;
    return -15;
#endif
}
