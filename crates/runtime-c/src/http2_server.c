/* Session operations are serialized by conn.lock. A dispatched stream
 * stays pinned until its handler returns, even after peer RST_STREAM. */
typedef struct {
    h2_stream io;
    uint8_t *method, *path;
    size_t method_len, path_len;
    nghttp2_nv *fields;
    size_t count, charge;
    int dispatched, replied, authority;
    tn_h2_event *waiters;
    int waiting; /* 1 input, 2 output credit */
    int pinned, closed, eof, discard, streaming, finished, deferred;
    size_t slot;
} h2_incoming;

typedef struct {
    h2_conn conn;
    void *workers[H2_STREAMS];
    size_t served;
    h2_incoming *slots[H2_STREAMS];
    size_t limit, maximum, dispatched, pending;
    int32_t highest;
    int failed;
    void *watch;
    tn_h2_event *driver;
    int notified;
} h2_server;

static void h2_incoming_free(h2_incoming *r) {
    if (!r) return;
    for (size_t i=0;i<r->count;i++) free(r->fields[i].name);
    free(r->fields);
    free(r->method);
    free(r->path);
    free(r->io.headers);
    free(r->io.body);
    free(r->io.upload);
    free(r);
}

static int h2_server_begin(nghttp2_session *s,const nghttp2_frame *f,void *ctx) {
    h2_server *server=ctx;
    if (f->headers.cat!=NGHTTP2_HCAT_REQUEST) {
        h2_stream *r=h2_get(s,f->hd.stream_id);
        if (!r) return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
        r->trailers=1;
        return 0;
    }
    size_t i=0;
    while (i<H2_STREAMS && server->slots[i]) ++i;
    if (i==H2_STREAMS || server->dispatched>=server->maximum) {
        nghttp2_submit_rst_stream(s,0,f->hd.stream_id,NGHTTP2_REFUSED_STREAM);
        return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    }
    h2_incoming *r=calloc(1,sizeof *r);
    if (!r) return NGHTTP2_ERR_CALLBACK_FAILURE;
    server->slots[i]=r;
    r->slot=i;
    r->io.id=f->hd.stream_id;
    r->io.limit=server->limit;
    r->io.conn=&server->conn;
    if (nghttp2_session_set_stream_user_data(s,r->io.id,r)) return NGHTTP2_ERR_CALLBACK_FAILURE;
    return 0;
}

static int h2_server_header(nghttp2_session *s,const nghttp2_frame *f,const uint8_t *name,
    size_t n,const uint8_t *value,size_t v,uint8_t flags,void *ctx) {
    (void)flags; (void)ctx;
    h2_incoming *r=(h2_incoming *)h2_get(s,f->hd.stream_id);
    if (!r || n+v+32>r->io.limit-r->io.charge) return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    r->io.charge+=n+v+32;
    if (r->io.trailers) return 0;
    if (h2_eq(name,n,":method") || h2_eq(name,n,":path")) {
        int path=n==5;
        uint8_t **part=path?&r->path:&r->method;
        if (*part || !v) return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
        *part=malloc(v);
        if (!*part) return NGHTTP2_ERR_CALLBACK_FAILURE;
        memcpy(*part,value,v);
        if (path) r->path_len=v; else r->method_len=v;
        return 0;
    }
    if (h2_eq(name,n,":scheme")) return h2_eq(value,v,"https")?0:NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    if (h2_eq(name,n,":authority")) {
        name=(const uint8_t *)"host"; n=4;
        r->authority=1;
    } else if (*name==':') return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    else if (r->authority && h2_eq(name,n,"host")) return 0;
    if (!r->io.headers && !(r->io.headers=malloc(r->io.limit))) return NGHTTP2_ERR_CALLBACK_FAILURE;
    uint8_t *p=r->io.headers+r->io.used;
    memcpy(p,name,n);
    memcpy(p+n,": ",2);
    memcpy(p+n+2,value,v);
    memcpy(p+n+2+v,"\r\n",2);
    r->io.used+=n+v+4;
    return 0;
}

static int h2_server_frame(nghttp2_session *s,const nghttp2_frame *f,void *ctx) {
    (void)ctx;
    if (f->hd.type!=NGHTTP2_HEADERS && f->hd.type!=NGHTTP2_DATA) return 0;
    h2_incoming *r=(h2_incoming *)h2_get(s,f->hd.stream_id);
    if (!r) return 0;
    if (f->hd.flags&NGHTTP2_FLAG_END_STREAM) r->eof=1;
    if (r->method && r->path) r->io.ready=1;
    else nghttp2_submit_rst_stream(s,0,r->io.id,NGHTTP2_PROTOCOL_ERROR);
    return 0;
}

static int h2_server_data(nghttp2_session *s,uint8_t flags,int32_t id,
                           const uint8_t *p,size_t n,void *ctx) {
    h2_incoming *r=(h2_incoming *)h2_get(s,id);
    if (r && r->discard)
        return nghttp2_session_consume(s,id,n)?NGHTTP2_ERR_CALLBACK_FAILURE:0;
    return h2_data(s,flags,id,p,n,ctx);
}

static void h2_discard_input(h2_incoming *r) {
    r->discard=1;
    if (r->io.size && !r->closed)
        nghttp2_session_consume_stream(r->io.conn->session,r->io.id,r->io.size);
    r->io.size=0;
    free(r->io.body);
    r->io.body=NULL;
}

static int h2_server_close(nghttp2_session *s,int32_t id,uint32_t error,void *ctx) {
    (void)error;
    h2_server *server=ctx;
    for (size_t i=0;i<H2_STREAMS;i++) {
        h2_incoming *r=server->slots[i];
        if (r && r->io.id==id) {
            // nghttp2 can schedule GOAWAY ahead of queued DATA. Drain
            // accepted replies first so peers see the final END_STREAM.
            int drained=r->dispatched && --server->pending==0 &&
                        server->dispatched==server->maximum;
            r->closed=1;
            if (!r->pinned) {
                server->slots[i]=NULL;
                h2_incoming_free(r);
            }
            if (drained && nghttp2_submit_goaway(s,0,server->highest,NGHTTP2_NO_ERROR,NULL,0))
                return NGHTTP2_ERR_CALLBACK_FAILURE;
            break;
        }
    }
    return 0;
}

static int h2_server_init(h2_server *server,size_t limit,size_t maximum) {
    server->limit=limit;
    server->maximum=maximum;
    nghttp2_session_callbacks *cb=NULL;
    nghttp2_option *opt=NULL;
    if (nghttp2_session_callbacks_new(&cb)) return -1;
    if (nghttp2_option_new(&opt)) { nghttp2_session_callbacks_del(cb); return -1; }
    nghttp2_option_set_no_auto_window_update(opt,1);
    nghttp2_session_callbacks_set_on_begin_headers_callback(cb,h2_server_begin);
    nghttp2_session_callbacks_set_on_header_callback(cb,h2_server_header);
    nghttp2_session_callbacks_set_on_frame_recv_callback(cb,h2_server_frame);
    nghttp2_session_callbacks_set_on_data_chunk_recv_callback(cb,h2_server_data);
    nghttp2_session_callbacks_set_on_stream_close_callback(cb,h2_server_close);
    int rc=nghttp2_session_server_new2(&server->conn.session,cb,server,opt);
    nghttp2_session_callbacks_del(cb);
    nghttp2_option_del(opt);
    if (rc) return -1;
    nghttp2_settings_entry settings[]={{NGHTTP2_SETTINGS_MAX_CONCURRENT_STREAMS,H2_STREAMS},
        {NGHTTP2_SETTINGS_MAX_HEADER_LIST_SIZE,(uint32_t)limit},
        {NGHTTP2_SETTINGS_INITIAL_WINDOW_SIZE,H2_WINDOW}};
    return nghttp2_submit_settings(server->conn.session,0,settings,3) ||
        nghttp2_session_set_local_window_size(server->conn.session,0,0,4*1024*1024);
}

static int h2_reply_field(h2_incoming *r,const uint8_t *name,size_t n,const uint8_t *value,size_t v) {
    if (!n || n+v+32>r->io.limit-r->charge ||
        !nghttp2_check_header_value_rfc9113(value,v)) return -1;
    uint8_t *copy=malloc(n+v);
    if (!copy) return -1;
    for (size_t i=0;i<n;i++) copy[i]=name[i]>='A' && name[i]<='Z'?name[i]+32:name[i];
    if (!nghttp2_check_header_name(copy,n) || *copy==':' || h2_eq(copy,n,"connection") || h2_eq(copy,n,"transfer-encoding") ||
        h2_eq(copy,n,"keep-alive") || h2_eq(copy,n,"proxy-connection") || h2_eq(copy,n,"upgrade") ||
        h2_eq(copy,n,"content-length") || h2_eq(copy,n,"te")) { free(copy); return -1; }
    if (v) memcpy(copy+n,value,v);
    nghttp2_nv *fields=realloc(r->fields,(r->count+2)*sizeof *fields);
    if (!fields) { free(copy); return -1; }
    r->fields=fields;
    r->fields[r->count++]=(nghttp2_nv){copy,copy+n,n,v,h2_eq(copy,n,"set-cookie")?NGHTTP2_NV_FLAG_NO_INDEX:0};
    r->charge+=n+v+32;
    return 0;
}

/* One pending DATA chunk per producer. nghttp2 requests bytes only
 * when both flow-control windows have credit. */
#define H2_CHUNK 16384u
static nghttp2_ssize h2_produce(nghttp2_session *s,int32_t id,uint8_t *buf,size_t cap,
        uint32_t *flags,nghttp2_data_source *source,void *ctx) {
    (void)source; (void)ctx;
    h2_incoming *r=(h2_incoming *)h2_get(s,id);
    if (!r) return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    size_t n=r->io.length-r->io.sent;
    if (!n && !r->finished) { r->deferred=1; return NGHTTP2_ERR_DEFERRED; }
    if (n>cap) n=cap;
    if (n) memcpy(buf,r->io.upload+r->io.sent,n);
    r->io.sent+=n;
    if (r->finished && r->io.sent==r->io.length) *flags|=NGHTTP2_DATA_FLAG_EOF;
    return (nghttp2_ssize)n;
}

static void h2_resume_writer(h2_incoming *r) {
    if (r->deferred) {
        r->deferred=0;
        nghttp2_session_resume_data(r->io.conn->session,r->io.id);
    }
}

static int h2_server_reply(h2_incoming *r,int64_t code,const uint8_t *body,size_t length) {
    if (r->streaming && (code==204 || code==304 || h2_eq(r->method,r->method_len,"HEAD"))) return -1;
    if (code<200 || code>599 || r->replied || ((code==204 || code==304) && length)) return -1;
    uint8_t status[3]={(uint8_t)(48+code/100),(uint8_t)(48+code/10%10),(uint8_t)(48+code%10)};
    nghttp2_nv *fields=malloc((r->count+1)*sizeof *fields);
    if (!fields) return -1;
    fields[0]=(nghttp2_nv){(uint8_t *)":status",status,7,3,0};
    if (r->count) memcpy(fields+1,r->fields,r->count*sizeof *fields);
    if (h2_eq(r->method,r->method_len,"HEAD")) length=0;
    if (length) {
        r->io.upload=malloc(length);
        if (!r->io.upload) { free(fields); return -1; }
        memcpy(r->io.upload,body,length);
        r->io.length=length;
    }
    nghttp2_data_provider2 provider={{0},r->streaming?h2_produce:h2_upload};
    int rc=nghttp2_submit_response2(r->io.conn->session,r->io.id,fields,r->count+1,(length || r->streaming)?&provider:NULL);
    free(fields);
    if (rc) return -1;
    r->replied=1;
    return 0;
}

#ifndef TN_H2_UNIT

extern void tn_blocking_worker_wait(void *);
extern void tn_blocking_worker_notify(void *);
extern int64_t tn_cancel_observe(int64_t);
extern void *tn_net_h2_watch_new(int64_t,int64_t);
extern void tn_net_h2_watch_free(void *);
extern void tn_net_h2_notify(void *);
extern int tn_net_h2_wait(void *,int,int64_t);

int64_t tn_h2_server_watch(uintptr_t handle,int64_t token) {
    h2_server *server=(h2_server *)handle;
    int64_t cancel=tn_cancel_observe(token);
    if (token && !cancel) return 0;
    server->watch=tn_net_h2_watch_new(server->conn.sock,cancel);
    return server->watch!=NULL;
}

int64_t tn_h2_server_wait(uintptr_t handle,int64_t deadline) {
    h2_server *server=(h2_server *)handle;
    h2_conn *c=&server->conn;
    return tn_net_h2_wait(server->watch,c->out_at<c->out_len,deadline);
}

/* The driver is the only socket pump in sync mode. Wake only streams that
 * can actually make progress. Shutdown wakes all outstanding operations. */
static void h2_wake_streams(h2_server *server) {
    for (size_t i=0;i<H2_STREAMS;++i) {
        h2_incoming *r=server->slots[i];
        if (!r || !r->waiting) continue;
        if (server->conn.dead || r->closed ||
            (r->waiting==1 ? r->io.size || r->eof : r->io.sent==r->io.length)) {
            r->waiting=0;
            if (server->watch) tn_blocking_worker_notify(server->workers[i]);
            else h2_signal(r->waiters);
        }
    }
}

/* Async handlers sleep on their stream, the driver on the socket and
 * a completion latch. Both predicates are rechecked under the session lock. */
static void h2_notify_driver(h2_server *server) {
    if (server->watch) tn_net_h2_notify(server->watch);
    else {
        server->notified=1;
        h2_signal(server->driver);
    }
}

uintptr_t tn_h2_driver_event(uintptr_t handle) {
    h2_server *server=(h2_server *)handle;
    h2_conn *c=&server->conn;
    tn_net_h2_lock(c->lock);
    uintptr_t e=h2_listen(c->lock,&server->driver,c,server->notified || c->dead);
    tn_net_h2_unlock(c->lock);
    return e;
}

uintptr_t tn_h2_body_event(uintptr_t handle,int64_t cooperative) {
    h2_incoming *r=(h2_incoming *)handle;
    h2_conn *c=r->io.conn;
    tn_net_h2_lock(c->lock);
    uintptr_t e=h2_listen(c->lock,&r->waiters,cooperative ? NULL : c,
                           !r->waiting || r->closed || c->dead);
    tn_net_h2_unlock(c->lock);
    return e;
}

void tn_h2_server_stop(uintptr_t handle) {
    h2_server *server=(h2_server *)handle;
    tn_net_h2_lock(server->conn.lock);
    server->conn.dead=1;
    h2_wake_streams(server);
    tn_net_h2_unlock(server->conn.lock);
}

int64_t tn_h2_stream_park(uintptr_t request) {
    h2_incoming *r=(h2_incoming *)request;
    h2_server *server=(h2_server *)r->io.conn;
    if (!server->watch) return 0;
    tn_blocking_worker_wait(server->workers[r->slot]);
    return 1;
}

/* The driver is the only producer. Each pinned slot has a private
 * worker on demand so a blocked upload cannot starve sibling streams. */
extern int tn_blocking_worker_submit(void **,void (*)(void *,uintptr_t),void *,uintptr_t);
extern void tn_blocking_worker_join(void *);

int64_t tn_h2_server_start(uintptr_t request,uintptr_t callback) {
    h2_incoming *r=(h2_incoming *)request;
    h2_server *server=(h2_server *)r->io.conn;
    // This connection uses one immutable TN closure until join.
    void **pair=(void **)callback;
    return tn_blocking_worker_submit(&server->workers[r->slot],
        (void (*)(void *,uintptr_t))pair[0],pair[1],request);
}

size_t tn_h2_server_join(uintptr_t handle,uintptr_t callback) {
    (void)callback; /* keep the closure rooted on the serving stack until join */
    h2_server *server=(h2_server *)handle;
    tn_net_h2_lock(server->conn.lock);
    server->conn.dead=1;
    h2_wake_streams(server);
    tn_net_h2_unlock(server->conn.lock);
    for (size_t i=0;i<H2_STREAMS;++i) {
        if (server->workers[i]) tn_blocking_worker_join(server->workers[i]);
    }
    tn_net_h2_watch_free(server->watch);
    server->watch=NULL;
    return server->served;
}

uintptr_t tn_h2_server_new(int64_t tls,uintptr_t sock,size_t limit,size_t maximum) {
    h2_server *server=calloc(1,sizeof *server);
    if (!server) return 0;
    if (h2_server_init(server,limit,maximum)) {
        nghttp2_session_del(server->conn.session);
        free(server);
        return 0;
    }
    /* The TN serving function keeps the negotiated transport alive. */
    server->conn.tls=tls;
    server->conn.sock=(int64_t)sock;
    if (tn_net_h2_arm(server->conn.sock,&server->conn.waitable)) {
        nghttp2_session_del(server->conn.session); free(server); return 0;
    }
    server->conn.lock=tn_net_h2_mutex_new();
    if (!server->conn.lock) {
        nghttp2_session_del(server->conn.session); free(server); return 0;
    }
    return (uintptr_t)server;
}

void tn_h2_server_drop(uintptr_t handle) {
    h2_server *server=(h2_server *)handle;
    nghttp2_session_del(server->conn.session);
    for (size_t i=0;i<H2_STREAMS;i++) h2_incoming_free(server->slots[i]);
    tn_net_h2_mutex_free(server->conn.lock);
    free(server);
}

static int h2_drained(h2_server *server) {
    h2_conn *c=&server->conn;
    return (server->dispatched==server->maximum || !nghttp2_session_want_read(c->session)) &&
           !server->pending && !c->wire_len && c->out_at==c->out_len &&
           !nghttp2_session_want_write(c->session) && !c->writing;
}

/* 0 blocked, 1 drained, 2 transport error, 3 handler error, 4 more pump work. */
static uintptr_t h2_next_locked(h2_server *server) {
    h2_conn *c=&server->conn;
    if (server->failed) return 3;
    server->notified=0;
    int progress=c->dead ? -1 : h2_pump(c);
    if (progress<0) { c->dead=1; return 2; }
    h2_wake_streams(server);
    if (h2_drained(server)) return 1;
    for (size_t i=0;i<H2_STREAMS;i++) {
        h2_incoming *r=server->slots[i];
        if (!r || r->closed || r->pinned || r->replied || !r->io.ready) continue;
        if (r->dispatched) {
            if (!r->discard || !r->eof) continue;
        } else {
            if (server->dispatched==server->maximum) continue;
            r->dispatched=1;
            ++server->pending;
            ++server->dispatched;
            if (server->highest<r->io.id) server->highest=r->io.id;
        }
        r->pinned=1;
        return (uintptr_t)r;
    }
    return progress ? 4 : 0;
}

uintptr_t tn_h2_server_next(uintptr_t handle) {
    h2_server *server=(h2_server *)handle;
    tn_net_h2_lock(server->conn.lock);
    uintptr_t result=h2_next_locked(server);
    tn_net_h2_unlock(server->conn.lock);
    return result;
}

/* Legacy metadata handlers start at END_STREAM. Return their input
 * credit while other streams continue running. */
int64_t tn_h2_server_wait_body(uintptr_t request) {
    h2_incoming *r=(h2_incoming *)request;
    h2_conn *c=r->io.conn;
    tn_net_h2_lock(c->lock);
    h2_discard_input(r);
    int wait=!r->eof && !r->closed;
    if (wait) r->pinned=0;
    if (((h2_server *)c)->watch) tn_net_h2_notify(((h2_server *)c)->watch);
    tn_net_h2_unlock(c->lock);
    return wait;
}

static void h2_release_locked(h2_incoming *r,int failed) {
    h2_server *server=(h2_server *)r->io.conn;
    r->pinned=0;
    if (!failed) ++server->served;
    if (r->closed) {
        server->slots[r->slot]=NULL;
        h2_incoming_free(r);
    } else {
        h2_discard_input(r);
        if (failed) server->failed=1;
    }
    h2_notify_driver(server);
}

void tn_h2_server_release(uintptr_t request,int64_t failed) {
    h2_incoming *r=(h2_incoming *)request;
    h2_conn *c=r->io.conn;
    tn_net_h2_lock(c->lock);
    h2_release_locked(r,failed);
    tn_net_h2_unlock(c->lock);
}

size_t tn_h2_server_part(uintptr_t request,int64_t part,uintptr_t out) {
    h2_incoming *r=(h2_incoming *)request;
    size_t n=part==0?r->method_len:part==1?r->path_len:r->io.used;
    if (out && n) memcpy((void *)out,part==0?r->method:part==1?r->path:r->io.headers,n);
    return n;
}
int64_t tn_h2_server_field(uintptr_t request,uintptr_t name,size_t n,uintptr_t value,size_t v) {
    h2_incoming *r=(h2_incoming *)request;
    h2_conn *c=r->io.conn;
    tn_net_h2_lock(c->lock);
    int rc=(r->closed || r->streaming)?0:r->replied?-1:h2_reply_field(r,(const uint8_t *)name,n,(const uint8_t *)value,v);
    tn_net_h2_unlock(c->lock);
    return rc;
}

int64_t tn_h2_server_send(uintptr_t request,int64_t status,uintptr_t body,size_t length) {
    h2_incoming *r=(h2_incoming *)request;
    h2_conn *c=r->io.conn;
    tn_net_h2_lock(c->lock);
    int rc=0;
    if (!r->closed) {
        if (r->streaming) {
            if (status!=0) nghttp2_submit_rst_stream(c->session,0,r->io.id,NGHTTP2_INTERNAL_ERROR);
            else { r->finished=1; h2_resume_writer(r); }
        } else rc=h2_server_reply(r,status,(const uint8_t *)body,length);
    }
    // Publish END_STREAM and retire the handler pin in one critical section.
    // A peer can reuse its credit as soon as the driver flushes this reply.
    // On failure the caller still owns the pin and takes the error path.
    if (!rc) h2_release_locked(r,0);
    tn_net_h2_unlock(c->lock);
    return rc;
}

int64_t tn_h2_server_begin(uintptr_t request,int64_t status) {
    h2_incoming *r=(h2_incoming *)request;
    h2_conn *c=r->io.conn;
    tn_net_h2_lock(c->lock);
    int rc=-1;
    if (!r->closed && !r->replied) {
        r->streaming=1;
        rc=h2_server_reply(r,status,NULL,0);
        if (rc) r->streaming=0;
        else h2_notify_driver((h2_server *)c);
    }
    tn_net_h2_unlock(c->lock);
    return rc;
}

/* Bit 0 selects write, bit 1 selects cooperative stream I/O.
 * Never retain addresses of caller-owned slices across suspension. */
int64_t tn_h2_server_io(uintptr_t request,uintptr_t bytes,size_t length,int64_t writing) {
    h2_incoming *r=(h2_incoming *)request;
    h2_conn *c=r->io.conn;
    h2_server *server=(h2_server *)c;
    tn_net_h2_lock(c->lock);
    int64_t rc=-2;
    int cooperative=writing>=2;
    writing&=1;
    int more=0;
    if (!server->watch && !cooperative && !r->closed && !c->dead) {
        more=h2_pump(c);
        if (more<0) c->dead=1;
        h2_wake_streams(server);
    }
    if (r->closed || c->dead || ((h2_server *)c)->failed) rc=-1;
    else if (!writing) {
        if (r->discard) rc=-3;
        else if (r->io.size || r->eof) rc=h2_consume(&r->io,(uint8_t *)bytes,length);
    } else if (!r->streaming || r->finished) rc=-3;
    else if (r->io.sent==r->io.length) {
        if (!r->io.upload) r->io.upload=malloc(H2_CHUNK);
        if (!r->io.upload) rc=-1;
        else {
            size_t n=length>H2_CHUNK?H2_CHUNK:length;
            memcpy(r->io.upload,(void *)bytes,n);
            r->io.sent=0; r->io.length=n;
            h2_resume_writer(r);
            rc=(int64_t)n;
        }
    }
    if (rc==-2 && more>0) rc=-4;
    else if (rc==-2) r->waiting=writing ? 2 : 1;
    else if (rc>0) h2_notify_driver(server);
    tn_net_h2_unlock(c->lock);
    return rc;
}

#endif
