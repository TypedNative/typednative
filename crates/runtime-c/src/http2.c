/* HTTP/2 client engine. Compiled after the vendored nghttp2 amalgamation. */
#include <string.h>
#include <stdio.h>

typedef struct tn_http_decoder tn_http_decoder;
typedef struct h2_conn h2_conn;
#define H2_UPLOAD_CHUNK 16384u
typedef struct h2_stream {
    int streaming, deferred, remote_end;
    size_t staged, offset;
    h2_conn *conn;
    tn_http_decoder *decoder;
    int blocking, reading;
    tn_h2_event *parked;
    int32_t id;
    uint32_t close_code;
    int status, ready, done, error, trailers;
    size_t limit, charge, used, pos, size, sent, length;
    uint8_t *headers, *body, *upload;
} h2_stream;

/* Called only under the session lock. The registration predicate is
 * also checked after polling, closing the poll/park race without an epoch. */
#ifndef TN_H2_UNIT
extern int64_t tn_cancel_signal(int64_t);
#endif
static int h2_headers_ready(h2_stream *r) {
    return r->ready && (!r->streaming || r->sent==r->length || r->remote_end || r->done);
}
static int h2_readable(h2_stream *r) {
    return r->done || r->error || (r->reading ? (r->size || r->remote_end)
                                             : (h2_headers_ready(r) || r->deferred));
}
static void h2_ready(h2_stream *r) {
#ifndef TN_H2_UNIT
    if (r->parked && h2_readable(r)) tn_cancel_signal(r->parked->signal);
#else
    (void)r;
#endif
}

static h2_stream *h2_get(nghttp2_session *s, int32_t id) {
    return nghttp2_session_get_stream_user_data(s,id);
}

static int h2_begin(nghttp2_session *s,const nghttp2_frame *f,void *ctx) {
    (void)ctx;
    h2_stream *r=h2_get(s,f->hd.stream_id);
    if (!r) return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    r->trailers=r->ready;
    if (!r->ready) { r->used=0; r->status=0; }
    return 0;
}

static int h2_header(nghttp2_session *s,const nghttp2_frame *f,const uint8_t *name,
    size_t n,const uint8_t *value,size_t v,uint8_t flags,void *ctx) {
    (void)flags; (void)ctx;
    h2_stream *r=h2_get(s,f->hd.stream_id);
    if (!r) return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    if (n+v+32 > r->limit-r->charge) {
        r->error=-3;
        return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    }
    r->charge+=n+v+32;
    if (r->trailers) return 0;
    if (n==7 && !memcmp(name,":status",7)) {
        if (v!=3) return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
        r->status=(value[0]-48)*100+(value[1]-48)*10+value[2]-48;
    } else {
        uint8_t *p=r->headers+r->used;
        memcpy(p,name,n); memcpy(p+n,": ",2);
        memcpy(p+n+2,value,v); memcpy(p+n+2+v,"\r\n",2);
        r->used+=n+v+4;
    }
    return 0;
}

static void h2_release_slot(h2_stream *r);
static void h2_capacity_changed(h2_conn *c);

static int h2_frame(nghttp2_session *s,const nghttp2_frame *f,void *ctx) {
    if (f->hd.type==NGHTTP2_GOAWAY) h2_capacity_changed(ctx);
    if (f->hd.type==NGHTTP2_HEADERS || f->hd.type==NGHTTP2_DATA) {
        h2_stream *r=h2_get(s,f->hd.stream_id);
        if (r && f->hd.type==NGHTTP2_HEADERS && !r->trailers && r->status>=200) r->ready=1;
        // A complete early response can arrive while our send window is zero.
        if (r && r->streaming && (f->hd.flags & NGHTTP2_FLAG_END_STREAM)) r->remote_end=1;
        if (r && r->ready) h2_ready(r);
    }
    return 0;
}

static int h2_close(nghttp2_session *s,int32_t id,uint32_t error,void *ctx) {
    (void)ctx;
    h2_stream *r=h2_get(s,id);
    if (r) {
        h2_release_slot(r);
        r->close_code=error;
        // nghttp2 also closes streams above GOAWAY.last_stream_id with
        // REFUSED_STREAM. Never replay after a response or a local error.
        if (!r->error && (error || !r->ready))
            r->error=error==NGHTTP2_REFUSED_STREAM && !r->ready && !r->status ? -5 : -1;
        h2_ready(r);
    }
    return 0;
}

#define H2_WINDOW 65535u
#define H2_STREAMS 64
struct h2_conn {
    nghttp2_session *session;
    int64_t tls, sock;
    void *lock;
    int refs, dead, active;
    uint8_t input[16384], output[18432];
    size_t input_at, input_len, out_at, out_len;
    const uint8_t *wire;
    size_t wire_len;
    int writing;
    uintptr_t waitable;
    h2_stream *driver;
    tn_h2_event *watcher;
    int pending_io;
    tn_h2_event *waiters, *capacity;
    unsigned queued;
};

static void h2_capacity_changed(h2_conn *c) {
#ifndef TN_H2_UNIT
    for (tn_h2_event *e=c->capacity;e;e=e->next) tn_cancel_signal(e->signal);
#else
    (void)c;
#endif
}

// Count streams, not response objects. Local cancellation detaches the
// nghttp2 user data, so close and cancel must share this transition.
static void h2_release_slot(h2_stream *r) {
    if (r->done) return;
    r->done=1;
    if (r->conn->active--==H2_STREAMS) h2_capacity_changed(r->conn);
}

/* Return connection credit immediately, stream credit only as the user
 * consumes bytes. A stalled stream therefore cannot block a sibling. */
static int h2_data(nghttp2_session *s,uint8_t flags,int32_t id,
                   const uint8_t *p,size_t n,void *ctx) {
    (void)flags; (void)ctx;
    h2_stream *r=h2_get(s,id);
    if (nghttp2_session_consume_connection(s,n)) return NGHTTP2_ERR_CALLBACK_FAILURE;
    if (!r || !n) return 0;
    if (n>H2_WINDOW-r->size) return NGHTTP2_ERR_CALLBACK_FAILURE;
    if (!r->body && !(r->body=malloc(H2_WINDOW))) return NGHTTP2_ERR_CALLBACK_FAILURE;
    size_t tail=(r->pos+r->size)%H2_WINDOW;
    size_t first=n<H2_WINDOW-tail?n:H2_WINDOW-tail;
    memcpy(r->body+tail,p,first);
    memcpy(r->body,p+first,n-first);
    r->size+=n;
    h2_ready(r);
    return 0;
}

static nghttp2_ssize h2_upload(nghttp2_session *s,int32_t id,uint8_t *buf,size_t cap,
        uint32_t *flags,nghttp2_data_source *source,void *ctx) {
    (void)source; (void)ctx;
    h2_stream *r=h2_get(s,id);
    if (!r) return NGHTTP2_ERR_TEMPORAL_CALLBACK_FAILURE;
    size_t n=r->length-r->sent;
    if (r->streaming) {
        // nghttp2 calls us with credit on both windows. Defer instead
        // of doing file I/O while holding the connection lock.
        if (!r->staged || r->remote_end) {
            r->deferred=1;
            h2_ready(r);
            return NGHTTP2_ERR_DEFERRED;
        }
        n=r->staged;
    }
    if (n>cap) n=cap;
    memcpy(buf,r->upload+(r->streaming?r->offset:r->sent),n);
    if (r->streaming) { r->offset+=n; r->staged-=n; }
    r->sent+=n;
    if (r->sent==r->length) {
        *flags|=NGHTTP2_DATA_FLAG_EOF;
        if (r->streaming && r->ready) h2_ready(r);
    }
    return (nghttp2_ssize)n;
}

static int h2_supply(h2_stream *r,const uint8_t *data,size_t n) {
    if (!r->streaming || !r->deferred || r->done || r->error || r->remote_end ||
        !data || !n || n>H2_UPLOAD_CHUNK || n>r->length-r->sent) return 0;
    if (nghttp2_session_resume_data(r->conn->session,r->id)) return 0;
    memcpy(r->upload,data,n);
    r->staged=n; r->offset=0; r->deferred=0;
    return 1;
}

static int h2_init(h2_conn *c) {
    nghttp2_session_callbacks *cb=NULL;
    nghttp2_option *opt=NULL;
    if (nghttp2_session_callbacks_new(&cb)) return -1;
    if (nghttp2_option_new(&opt)) { nghttp2_session_callbacks_del(cb); return -1; }
    nghttp2_option_set_no_auto_window_update(opt,1);
    nghttp2_option_set_peer_max_concurrent_streams(opt,H2_STREAMS);
    nghttp2_session_callbacks_set_on_begin_headers_callback(cb,h2_begin);
    nghttp2_session_callbacks_set_on_header_callback(cb,h2_header);
    nghttp2_session_callbacks_set_on_frame_recv_callback(cb,h2_frame);
    nghttp2_session_callbacks_set_on_data_chunk_recv_callback(cb,h2_data);
    nghttp2_session_callbacks_set_on_stream_close_callback(cb,h2_close);
    int rc=nghttp2_session_client_new2(&c->session,cb,c,opt);
    nghttp2_session_callbacks_del(cb);
    nghttp2_option_del(opt);
    if (rc) return -1;
    nghttp2_settings_entry settings[]={{NGHTTP2_SETTINGS_ENABLE_PUSH,0},
        {NGHTTP2_SETTINGS_HEADER_TABLE_SIZE,4096},
        {NGHTTP2_SETTINGS_INITIAL_WINDOW_SIZE,H2_WINDOW}};
    return nghttp2_submit_settings(c->session,0,settings,3) ||
        nghttp2_session_set_local_window_size(c->session,0,0,4*1024*1024);
}

static int h2_eq(const uint8_t *s,size_t n,const char *lit) {
    return strlen(lit)==n && !memcmp(s,lit,n);
}

/* Use the managed client's validated request bytes, never a second URL
 * parser. nghttp2_submit_request2 copies all pseudo-fields and regular fields. */
static int h2_submit(h2_conn *c,h2_stream *r,uint8_t *wire,size_t size) {
    nghttp2_nv *fields=calloc(size/3+5,sizeof *fields);
    if (!fields) return -1;
    uint8_t *end=wire+size, *p=memchr(wire,' ',size);
    int result=-1;
    if (!p) goto finish;
    uint8_t *path=p+1,*space=memchr(path,' ',(size_t)(end-path));
    if (!space) goto finish;
    fields[0]=(nghttp2_nv){(uint8_t*)":method",wire,7,(size_t)(p-wire),0};
    fields[1]=(nghttp2_nv){(uint8_t*)":scheme",(uint8_t*)"https",7,5,0};
    fields[2]=(nghttp2_nv){(uint8_t*)":path",path,5,(size_t)(space-path),0};
    size_t count=4;
    p=memchr(space,'\n',(size_t)(end-space));
    if (!p) goto finish;
    ++p;
    while (p<end && *p!='\r') {
        uint8_t *e=memchr(p,'\r',(size_t)(end-p));
        if (!e || end-e<2) goto finish;
        uint8_t *sep=memchr(p,':',(size_t)(e-p));
        if (!sep) goto finish;
        for (uint8_t *q=p;q<sep;q++) if (*q>='A' && *q<='Z') *q+=32;
        uint8_t *v=sep+1;
        while (v<e && (*v==' ' || *v=='\t')) ++v;
        size_t n=(size_t)(sep-p), m=(size_t)(e-v);
        while (m && (v[m-1]==' ' || v[m-1]=='\t')) --m;
        if (h2_eq(p,n,"host")) fields[3]=(nghttp2_nv){(uint8_t*)":authority",v,10,m,0};
        else if (h2_eq(p,n,"te") && !h2_eq(v,m,"trailers")) goto finish;
        else if (!h2_eq(p,n,"connection") && !h2_eq(p,n,"keep-alive") &&
                 !h2_eq(p,n,"upgrade") && !h2_eq(p,n,"transfer-encoding") &&
                 !h2_eq(p,n,"proxy-connection") && !h2_eq(p,n,"proxy-authorization")) {
            uint8_t sensitive=h2_eq(p,n,"authorization")||h2_eq(p,n,"cookie") ? NGHTTP2_NV_FLAG_NO_INDEX : 0;
            fields[count++]=(nghttp2_nv){p,v,n,m,sensitive};
        }
        p=e+2;
    }
    if (!fields[3].valuelen) goto finish;
    nghttp2_data_provider2 provider={{0},h2_upload};
    r->conn=c;
    r->id=nghttp2_submit_request2(c->session,NULL,fields,count,r->length?&provider:NULL,r);
    if (r->id>0) { ++c->active; result=0; }
finish:
    free(fields);
    return result;
}

static int h2_consume(h2_stream *r,uint8_t *out,size_t cap) {
    size_t n=r->size<cap?r->size:cap;
    size_t first=n<H2_WINDOW-r->pos?n:H2_WINDOW-r->pos;
    if (n) {
        memcpy(out,r->body+r->pos,first);
        memcpy(out+first,r->body,n-first);
        r->pos=(r->pos+n)%H2_WINDOW;
        r->size-=n;
        if (!r->done && nghttp2_session_consume_stream(r->conn->session,r->id,n)) return -1;
    }
    return (int)n;
}

#ifndef TN_H2_UNIT
extern int64_t tn_tls_h2_retain(int64_t);
extern int64_t tn_tls_h2_step(int64_t,const uint8_t *,size_t);
extern void tn_tls_release(int64_t);
extern int64_t tn_tls_feed(int64_t,uintptr_t,uintptr_t);
extern int64_t tn_tls_read_copy(int64_t,uintptr_t,uintptr_t);
extern int64_t tn_tls_output_copy(int64_t,uintptr_t,uintptr_t);
extern int64_t tn_tls_result_count(int64_t);
extern int64_t tn_net_h2_retain(int64_t);
extern int64_t tn_net_h2_io(int64_t,uint8_t *,int,int);
extern int64_t tn_net_close(int64_t);

typedef struct { void *lock; int mode; h2_conn *conn; tn_h2_event *waiters; } h2_pool;

extern void *tn_net_h2_mutex_new(void);
extern void tn_net_h2_mutex_free(void *);
extern void tn_net_h2_lock(void *);
extern void tn_net_h2_unlock(void *);

extern int64_t tn_cancel_new(int64_t);
extern int64_t tn_cancel_release(int64_t);
extern int64_t tn_cancel_wait_handle(int64_t);
extern int tn_net_h2_arm(int64_t,uintptr_t *);
extern int tn_net_h2_ack(int64_t);

static void h2_signal(tn_h2_event *e) {
    for (;e;e=e->next) tn_cancel_signal(e->signal);
}

/* Called with the owner lock held. Capture the current OS interest and
 * register atomically with checking the predicate, including dial handoff. */
static uintptr_t h2_listen(void *lock,tn_h2_event **head,h2_conn *c,int ready) {
    tn_h2_event *e=calloc(1,sizeof *e);
    if (!e) return 0;
    e->signal=tn_cancel_new(1);
    if (!tn_cancel_wait_handle(e->signal)) {
        tn_cancel_release(e->signal); free(e); return 0;
    }
    if (c) {
        e->socket=c->waitable;
        e->interest=c->out_at<c->out_len ? 2 : 1;
    }
    e->lock=lock;
    e->head=head;
    e->next=*head;
    *head=e;
    if (ready) tn_cancel_signal(e->signal);
    return (uintptr_t)e;
}

/* One executor registration watches the socket. Other tasks watch their
 * own latch. If the watcher is dropped, pass readiness to one successor
 * even when the cancelled task never resumes its HTTP continuation. */
static void h2_rearm_async(h2_conn *c) {
    if (c->dead || c->driver || c->watcher) return;
    for (tn_h2_event *e=c->waiters;e;e=e->next) {
        h2_stream *r=e->stream;
        if (!r->blocking) { tn_cancel_signal(e->signal); return; }
    }
}

static void h2_unref(h2_conn *c);

void tn_h2_unlisten(uintptr_t handle) {
    tn_h2_event *e=(tn_h2_event *)handle;
    if (!e) return;
    tn_net_h2_lock(e->lock);
    tn_h2_event **link=e->head;
    while (*link!=e) link=&(*link)->next;
    *link=e->next;
    if (e->stream) {
        h2_stream *r=e->stream;
        h2_conn *c=r->conn;
        r->parked=NULL;
        if (c->watcher==e) c->watcher=NULL;
        if (!r->blocking) h2_rearm_async(c);
    }
    if (e->capacity_owner) --e->capacity_owner->queued;
    tn_net_h2_unlock(e->lock);
    h2_unref(e->capacity_owner);
    tn_cancel_release(e->signal);
    free(e);
}

// Pin the selected session while parked. Recheck under both locks in
// pool -> session order since a slot or the entire session may have changed.
uintptr_t tn_h2_capacity_event(uintptr_t handle) {
    h2_pool *p=(h2_pool *)handle;
    tn_net_h2_lock(p->lock);
    h2_conn *c=p->conn;
    uintptr_t result=0;
    if (c) {
        tn_net_h2_lock(c->lock);
        if (!c->dead && c->active>=H2_STREAMS && nghttp2_session_check_request_allowed(c->session)) {
            if (c->queued<H2_STREAMS)
                result=h2_listen(c->lock,&c->capacity,NULL,0);
            if (result) {
                ((tn_h2_event *)result)->capacity_owner=c;
                ++c->queued;
                __atomic_add_fetch(&c->refs,1,__ATOMIC_RELAXED);
            }
        } else result=1;
        tn_net_h2_unlock(c->lock);
    } else result=1;
    tn_net_h2_unlock(p->lock);
    return result;
}

uintptr_t tn_h2_dial_event(uintptr_t handle) {
    h2_pool *p=(h2_pool *)handle;
    tn_net_h2_lock(p->lock);
    uintptr_t e=h2_listen(p->lock,&p->waiters,NULL,p->mode!=3);
    tn_net_h2_unlock(p->lock);
    return e;
}

uintptr_t tn_h2_client_event(uintptr_t handle) {
    h2_stream *r=(h2_stream *)handle;
    h2_conn *c=r->conn;
    tn_net_h2_lock(c->lock);
    int owner=c->driver==r;
    int ready=c->dead || h2_readable(r) || (owner && c->pending_io) ||
              (r->blocking && !c->driver);
    int watch=!r->blocking && !c->driver && !c->watcher;
    uintptr_t e=h2_listen(c->lock,&c->waiters,watch || owner ? c : NULL,ready);
    if (e) {
        r->parked=(tn_h2_event *)e;
        r->parked->stream=r;
        if (watch) c->watcher=r->parked;
    }
    tn_net_h2_unlock(c->lock);
    return e;
}

/* A synchronous poll keeps the lease across a native wait. Never retain
 * it across a return to application code. Followers consume buffered data
 * and notify the owner when they queue work or restore flow credit. */
static void h2_kick(h2_conn *c) {
    if (!c->driver) return;
    c->pending_io=1;
    if (c->driver->parked) tn_cancel_signal(c->driver->parked->signal);
}

static void h2_yield_driver(h2_conn *c,h2_stream *r) {
    if (c->driver!=r) return;
    c->driver=NULL;
    c->pending_io=0;
    if (c->dead) return;
    // Transfer to the oldest blocked synchronous reader. Registrations
    // are prepended, so the last eligible waiter is the oldest.
    for (tn_h2_event *e=c->waiters;e;e=e->next) {
        h2_stream *next=e->stream;
        if (next->blocking && !h2_readable(next)) c->driver=next;
    }
    if (c->driver) {
        h2_kick(c);
        return;
    }
    h2_rearm_async(c);
}

static void h2_unref(h2_conn *c) {
    if (!c || __atomic_sub_fetch(&c->refs,1,__ATOMIC_ACQ_REL)) return;
    nghttp2_session_del(c->session);
    tn_tls_release(c->tls);
    tn_net_close(c->sock);
    tn_net_h2_mutex_free(c->lock);
    free(c);
}
uintptr_t tn_h2_pool_new(void) {
    h2_pool *p=calloc(1,sizeof *p);
    if (!p) return 0;
    p->lock=tn_net_h2_mutex_new();
    if (!p->lock) { free(p); return 0; }
    return (uintptr_t)p;
}
void tn_h2_pool_drop(uintptr_t handle) {
    h2_pool *p=(h2_pool *)handle;
    if (p) { h2_unref(p->conn); tn_net_h2_mutex_free(p->lock); free(p); }
}

/* 0 waiting for another dial, 1 HTTP/1 pool, 2 multiplex, 3 dial owner, 4 full. */
int64_t tn_h2_claim(uintptr_t handle) {
    h2_pool *p=(h2_pool *)handle;
    tn_net_h2_lock(p->lock);
    h2_conn *c=p->conn;
    int full=0;
    if (c) {
        tn_net_h2_lock(c->lock);
        full=c->active>=H2_STREAMS;
        int drain=c->dead || !nghttp2_session_check_request_allowed(c->session);
        tn_net_h2_unlock(c->lock);
        if (drain) { p->conn=NULL; p->mode=0; h2_unref(c); }
    }
    int mode=p->mode;
    if (!mode) { p->mode=3; mode=3; }
    else if (mode==3) mode=0;
    else if (mode==2 && full) mode=4;
    tn_net_h2_unlock(p->lock);
    return mode;
}

void tn_h2_abandon(uintptr_t handle) {
    h2_pool *p=(h2_pool *)handle;
    if (!p) return;
    tn_net_h2_lock(p->lock);
    if (p->mode==3) { p->mode=0; h2_signal(p->waiters); }
    tn_net_h2_unlock(p->lock);
}
int64_t tn_h2_install(uintptr_t handle,int64_t tls,uintptr_t sock) {
    h2_pool *p=(h2_pool *)handle;
    h2_conn *c=NULL;
    if (tls) {
        c=calloc(1,sizeof *c);
        if (!c) return -1;
        if (h2_init(c) || tn_tls_h2_retain(tls)) {
            nghttp2_session_del(c->session); free(c); return -1;
        }
        if (tn_net_h2_arm((int64_t)sock,&c->waitable) || tn_net_h2_retain((int64_t)sock)) {
            tn_tls_release(tls); nghttp2_session_del(c->session); free(c); return -1;
        }
        c->refs=1; c->tls=tls; c->sock=(int64_t)sock;
        c->lock=tn_net_h2_mutex_new();
        if (!c->lock) {
            tn_net_close(c->sock); tn_tls_release(tls);
            nghttp2_session_del(c->session); free(c); return -1;
        }
    }
    tn_net_h2_lock(p->lock);
    p->conn=c; p->mode=tls?2:1;
    h2_signal(p->waiters);
    tn_net_h2_unlock(p->lock);
    return 0;
}

/* A single caller drives all streams for at most a few records. No lock
 * is held over a socket wait, scheduler suspension or user callback. */
static int h2_pump(h2_conn *c) {
    if (c->waitable && tn_net_h2_ack(c->sock)) return -1;
    uint8_t data[16384];
    for (int step=0;step<16;step++) {
        if (c->out_at<c->out_len) {
            int64_t n=tn_net_h2_io(c->sock,c->output+c->out_at,(int)(c->out_len-c->out_at),1);
            if (n<=0) return (int)n;
            c->out_at+=(size_t)n;
            continue;
        }
        if (c->input_len) {
            int64_t n=tn_tls_feed(c->tls,(uintptr_t)(c->input+c->input_at),c->input_len);
            if (n<0) return -1;
            c->input_len-=(size_t)n; c->input_at+=(size_t)n;
        }
        if (!c->writing) {
            if (!c->wire_len) {
                nghttp2_ssize n=nghttp2_session_mem_send2(c->session,&c->wire);
                if (n<0) return -1;
                c->wire_len=(size_t)n;
            }
            c->writing=c->wire_len?3:2;
        }
        int write_op=c->writing==3;
        int64_t rc=tn_tls_h2_step(c->tls,write_op?c->wire:NULL,c->wire_len);
        if (rc<0) return -1;
        if (rc==2) {
            int64_t n=tn_tls_output_copy(c->tls,(uintptr_t)c->output,sizeof c->output);
            if (n<=0) return -1;
            c->out_at=0; c->out_len=(size_t)n;
        } else if (rc==1) {
            if (!write_op) c->writing=0;
            if (c->input_len) continue;
            int64_t n=tn_net_h2_io(c->sock,c->input,sizeof c->input,0);
            if (n<=0) return (int)n;
            c->input_len=(size_t)n; c->input_at=0;
        } else if (!rc) {
            c->writing=0;
            if (write_op) {
                int64_t n=tn_tls_result_count(c->tls);
                if (n<=0 || (size_t)n>c->wire_len) return -1;
                c->wire+=n; c->wire_len-=(size_t)n;
            } else {
                int64_t n=tn_tls_read_copy(c->tls,(uintptr_t)data,sizeof data);
                if (n<=0 || nghttp2_session_mem_recv2(c->session,data,(size_t)n)!=n) return -1;
            }
        }
    }
    return 1;
}

uintptr_t tn_h2_submit(uintptr_t handle,uintptr_t wire,size_t size,uintptr_t body,size_t length,size_t limit) {
    h2_pool *p=(h2_pool *)handle;
    tn_net_h2_lock(p->lock);
    h2_conn *c=p->conn;
    if (c) __atomic_add_fetch(&c->refs,1,__ATOMIC_RELAXED);
    tn_net_h2_unlock(p->lock);
    // 1 asks the caller to reclaim before any bytes have been submitted.
    if (!c) return 1;
    uintptr_t retry=0;
    h2_stream *r=calloc(1,sizeof *r);
    if (!r || !(r->headers=malloc(limit))) goto fail;
    r->limit=limit;
    if (length) {
        // Null body with a known nonzero length selects a pull producer.
        r->streaming=!body;
        if (!(r->upload=malloc(body?length:H2_UPLOAD_CHUNK))) goto fail;
        if (body) memcpy(r->upload,(void *)body,length);
        r->length=length;
    }
    tn_net_h2_lock(c->lock);
    retry=c->dead || c->active>=H2_STREAMS || !nghttp2_session_check_request_allowed(c->session);
    if (retry || h2_submit(c,r,(uint8_t *)wire,size)) {
        tn_net_h2_unlock(c->lock); goto fail;
    }
    h2_kick(c);
    tn_net_h2_unlock(c->lock);
    return (uintptr_t)r;
fail:
    if (r) { free(r->headers); free(r->upload); free(r); }
    h2_unref(c); return retry;
}

void tn_h2_supply(uintptr_t handle,uintptr_t data,size_t n) {
    h2_stream *r=(h2_stream *)handle;
    h2_conn *c=r->conn;
    tn_net_h2_lock(c->lock);
    // Another driver may have received a reset or a complete response
    // during the read. Preserve its result for the next poll.
    if (!c->dead && !r->done && !r->error && !r->remote_end) {
        if (!h2_supply(r,(const uint8_t *)data,n)) r->error=-1;
        else {
            h2_kick(c);
            if (c->watcher) tn_cancel_signal(c->watcher->signal);
        }
    }
    tn_net_h2_unlock(c->lock);
}

extern tn_http_decoder *tn_http_inflater_new(int64_t);
extern void tn_http_inflater_free(tn_http_decoder *);
extern int64_t tn_http_inflate_body(tn_http_decoder **,
    int64_t (*)(uintptr_t,uintptr_t,uintptr_t,size_t),uintptr_t,uintptr_t,uintptr_t,size_t);

int64_t tn_h2_decode(uintptr_t handle,int64_t coding) {
    h2_stream *r=(h2_stream *)handle;
    if (!coding || r->status==204 || r->status==304) return 1;
    r->decoder=tn_http_inflater_new(coding);
    return r->decoder!=NULL;
}

static int64_t h2_source(uintptr_t handle,uintptr_t unused,uintptr_t out,size_t cap) {
    (void)unused;
    h2_stream *r=(h2_stream *)handle;
    if (!r->size && !r->done && !r->remote_end) return -1; /* HTTP_NEED */
    int n=h2_consume(r,(uint8_t *)out,cap);
    return n<0?-2:n;
}

void tn_h2_cancel(uintptr_t handle) {
    h2_stream *r=(h2_stream *)handle;
    if (!r) return;
    h2_conn *c=r->conn;
    tn_net_h2_lock(c->lock);
    if (!r->done && !c->dead) {
        nghttp2_session_set_stream_user_data(c->session,r->id,NULL);
        if (nghttp2_submit_rst_stream(c->session,0,r->id,NGHTTP2_CANCEL)) c->dead=1;
        else if (c->driver && c->driver!=r) h2_kick(c);
        else {
            int more=h2_pump(c);
            if (more<0) c->dead=1;
            else if (c->watcher && (more || c->watcher->interest!=(c->out_at<c->out_len ? 2 : 1)))
                tn_cancel_signal(c->watcher->signal);
        }
    }
    h2_yield_driver(c,r);
    if (c->dead) { h2_signal(c->waiters); h2_capacity_changed(c); }
    h2_release_slot(r);
    r->error=-1;
    tn_net_h2_unlock(c->lock);
}

void tn_h2_drop(uintptr_t handle) {
    h2_stream *r=(h2_stream *)handle;
    if (!r) return;
    h2_conn *c=r->conn;
    tn_h2_cancel(handle);
    tn_http_inflater_free(r->decoder);
    free(r->headers); free(r->body); free(r->upload); free(r);
    h2_unref(c);
}

/* -2 would block, -3 header limit, -1 terminal. Once ready the header
 * bytes are immutable, even when the peer sends trailers. */
int64_t tn_h2_poll(uintptr_t handle,uintptr_t out,size_t cap,int64_t blocking) {
    h2_stream *r=(h2_stream *)handle;
    h2_conn *c=r->conn;
    tn_net_h2_lock(c->lock);
    r->blocking=blocking!=0;
    r->reading=out!=0;
    int more=0;
    if (!c->dead && !h2_readable(r) &&
        (!c->driver || c->driver==r)) {
        if (blocking) {
            c->driver=r;
            if (c->watcher) tn_cancel_signal(c->watcher->signal);
        }
        c->pending_io=0;
        more=h2_pump(c);
        if (more<0) { c->dead=1; h2_signal(c->waiters); h2_capacity_changed(c); }
        else if (c->watcher && c->watcher->interest!=(c->out_at<c->out_len ? 2 : 1))
            tn_cancel_signal(c->watcher->signal);
    }
    size_t buffered=r->size;
    int64_t result=-2;
    if (r->error) result=r->error;
    else if (!out && h2_headers_ready(r)) result=r->status;
    else if (!out && r->deferred && !c->dead) result=-6; // pull one upload block
    else if (out && r->decoder) {
        int64_t n=tn_http_inflate_body(&r->decoder,h2_source,handle,0,out,cap);
        result=n==-1 && !c->dead ? -2 : n<0 ? -1 : n;
        if (result==-1) r->error=-1;
    }
    else if (out && (r->size || r->done || r->remote_end)) result=h2_consume(r,(uint8_t *)out,cap);
    else if (c->dead) result=-1;
    // An inflater can restore credit without producing a single byte.
    // Drain any queued WINDOW_UPDATE before parking for more input.
    if (out && r->size<buffered && !r->done) {
        if (c->driver && c->driver!=r) h2_kick(c);
        else if (result==-2) more=1;
    }
    if (result==-2) {
        if (more>0 || (out && r->size)) result=-4;
        else if (r->done) result=-1;
    }
    if (result!=-2 && result!=-4) h2_yield_driver(c,r);
    tn_net_h2_unlock(c->lock);
    return result;
}
size_t tn_h2_headers(uintptr_t handle,uintptr_t out) {
    h2_stream *r=(h2_stream *)handle;
    if (out && r->used) memcpy((void *)out,r->headers,r->used);
    return r->used;
}
#endif
