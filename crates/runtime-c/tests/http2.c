// The wire checks invoke the API under assert, even in optimized cross builds.
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
static void hpack_vectors(void) {
    /* RFC 7541 C.4.1, Huffman + incremental indexing. */
    uint8_t wire[]={0x82,0x86,0x84,0x41,0x8c,0xf1,0xe3,0xc2,0xe5,0xf2,0x3a,0x6b,0xa0,0xab,0x90,0xf4,0xff};
    nghttp2_hd_inflater *in;
    assert(!nghttp2_hd_inflate_new(&in));
    nghttp2_nv field;
    int flags=0,count=0;
    size_t offset=0;
    while (!(flags & NGHTTP2_HD_INFLATE_FINAL)) {
        nghttp2_ssize n=nghttp2_hd_inflate_hd3(in,&field,&flags,wire+offset,sizeof wire-offset,1);
        assert(n>=0); offset+=(size_t)n;
        if (flags&NGHTTP2_HD_INFLATE_EMIT) {
            if (++count==4) assert(field.valuelen==15 && !memcmp(field.value,"www.example.com",15));
        }
    }
    assert(count==4 && offset==sizeof wire);
    nghttp2_hd_inflate_end_headers(in);
    uint8_t dynamic=0xbe;
    assert(nghttp2_hd_inflate_hd3(in,&field,&flags,&dynamic,1,1)==1);
    assert(field.valuelen==15 && !memcmp(field.value,"www.example.com",15));
    nghttp2_hd_inflate_end_headers(in);
    uint8_t bad=0x80;
    assert(nghttp2_hd_inflate_hd3(in,&field,&flags,&bad,1,1)<0);
    nghttp2_hd_inflate_del(in);
}

static void feed(h2_conn *c,uint8_t type,uint8_t flags,int id,const uint8_t *p,size_t n) {
    uint8_t hdr[]={0,(uint8_t)(n>>8),(uint8_t)n,type,flags,0,0,0,(uint8_t)id};
    for(size_t i=0;i<9;i++) {
        nghttp2_ssize count=nghttp2_session_mem_recv2(c->session,hdr+i,1);
        if (count!=1) fprintf(stderr,"frame %u stream %d pos %zu recv=%lld\n",type,id,i,(long long)count);
        assert(count==1);
    }
    if(n) assert(nghttp2_session_mem_recv2(c->session,p,n)==(nghttp2_ssize)n);
}
// A provider may be called only with both connection and stream credit.
// Force different sized windows and verify bytes across repeated deferrals.
static void upload_credit(void) {
    h2_conn c={0};
    assert(!h2_init(&c));
    uint8_t head[]="POST / HTTP/1.1\r\nHost: example.org\r\nContent-Length: 65537\r\n\r\n";
    uint8_t data[H2_UPLOAD_CHUNK];
    h2_stream r={.streaming=1,.length=65537,.upload=data};
    const uint8_t *wire;
    while(nghttp2_session_mem_send2(c.session,&wire)>0) {}
    uint8_t settings[]={0,4,0,0,0,0};
    feed(&c,4,0,0,settings,sizeof settings);
    assert(!h2_submit(&c,&r,head,sizeof head-1));
    while(nghttp2_session_mem_send2(c.session,&wire)>0) assert(wire[3]!=NGHTTP2_DATA);
    assert(!r.deferred && !r.sent);
    uint8_t credit[]={0,0,0,3};
    feed(&c,8,0,r.id,credit,4);
    assert(!nghttp2_session_mem_send2(c.session,&wire) && r.deferred);
    uint8_t block[H2_UPLOAD_CHUNK];
    memset(block,42,sizeof block);
    assert(!h2_supply(&r,block,0) && !h2_supply(&r,block,sizeof block+1));
    assert(h2_supply(&r,block,sizeof block));
    assert(!h2_supply(&r,block,1));
    assert(nghttp2_session_mem_send2(c.session,&wire)==12 && wire[3]==NGHTTP2_DATA);
    assert(!nghttp2_session_mem_send2(c.session,&wire) && !r.deferred && r.sent==3);
    uint8_t more[]={0,1,0,0};
    feed(&c,8,0,r.id,more,4);
    while (r.sent<65535) {
        nghttp2_ssize n=nghttp2_session_mem_send2(c.session,&wire);
        if (!n) {
            assert(r.deferred && h2_supply(&r,block,sizeof block));
        } else {
            assert(n>9 && wire[3]==NGHTTP2_DATA && !(wire[4]&NGHTTP2_FLAG_END_STREAM));
            for (nghttp2_ssize i=9;i<n;i++) assert(wire[i]==42);
        }
    }
    assert(!nghttp2_session_mem_send2(c.session,&wire) && !r.deferred);
    feed(&c,8,0,0,credit,4);
    assert(nghttp2_session_mem_send2(c.session,&wire)==10 && r.sent==65536);
    assert(!nghttp2_session_mem_send2(c.session,&wire) && r.deferred);
    assert(!h2_supply(&r,block,2) && h2_supply(&r,block,1));
    assert(nghttp2_session_mem_send2(c.session,&wire)==10 && wire[9]==42);
    assert((wire[4]&NGHTTP2_FLAG_END_STREAM) && r.sent==65537);

    // A sibling can drive the connection while the worker reads. Headers
    // alone must not end the upload, but END_STREAM must reject late data.
    h2_stream early={.streaming=1,.length=65537,.upload=data,.limit=4096};
    assert(!h2_submit(&c,&early,head,sizeof head-1));
    while(nghttp2_session_mem_send2(c.session,&wire)>0) {}
    feed(&c,8,0,early.id,credit,4);
    assert(!nghttp2_session_mem_send2(c.session,&wire) && early.deferred);
    uint8_t ok=0x88; // indexed :status 200
    feed(&c,1,4,early.id,&ok,1);
    assert(early.ready && !h2_headers_ready(&early));
    feed(&c,0,1,early.id,NULL,0);
    assert(h2_headers_ready(&early) && !early.done && !h2_supply(&early,block,1));
    nghttp2_session_del(c.session);
}

static void multiplex(void) {
    h2_conn c={0};
    assert(!h2_init(&c));
    uint8_t head[]="GET / HTTP/1.1\r\nHost: example.org\r\n\r\n", headers[256];
    h2_stream a={.headers=headers,.limit=256}, b={.headers=headers,.limit=256};
    assert(!h2_submit(&c,&a,head,sizeof head-1));
    assert(!h2_submit(&c,&b,head,sizeof head-1));
    assert(a.id==1 && b.id==3);
    const uint8_t *wire;
    assert(nghttp2_session_mem_send2(c.session,&wire)==24);
    assert(!memcmp(wire,"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n",24));
    while(nghttp2_session_mem_send2(c.session,&wire)>0) {}
    feed(&c,4,0,0,NULL,0);
    uint8_t ping[8]={1},ok=0x88;
    feed(&c,6,0,0,ping,8);
    int ack=0;
    while(nghttp2_session_mem_send2(c.session,&wire)>0) if(wire[4]&1) ack++;
    assert(ack==2);
    feed(&c,1,4,1,&ok,1);
    feed(&c,1,4,3,&ok,1);
    uint8_t data[16384]={7};
    for(int i=0;i<4;i++) feed(&c,0,0,1,data,i==3?16383:16384);
    assert(a.size==65535 && a.ready);
    feed(&c,0,1,3,data,1);
    assert(b.done && !b.error && b.status==200 && c.active==1);
    assert(h2_consume(&b,data,1)==1 && data[0]==7);
    assert(h2_consume(&a,data,sizeof data)==16384);
    assert(h2_consume(&a,data,sizeof data)==16384);
    int update=0;
    while(nghttp2_session_mem_send2(c.session,&wire)>0) if(wire[3]==8 && wire[8]==1) update++;
    assert(update);
    uint8_t reset[]={0,0,0,8};
    feed(&c,3,0,1,reset,4);
    assert(a.done && a.error==-1 && a.close_code==NGHTTP2_CANCEL && !b.error);
    assert(c.active==0);
    h2_stream refused={.headers=headers,.limit=256}, excluded={.headers=headers,.limit=256};
    assert(!h2_submit(&c,&refused,head,sizeof head-1));
    assert(!h2_submit(&c,&excluded,head,sizeof head-1));
    while(nghttp2_session_mem_send2(c.session,&wire)>0) {}
    assert(c.active==2);
    reset[3]=NGHTTP2_REFUSED_STREAM;
    feed(&c,3,0,refused.id,reset,4);
    assert(refused.error==-5 && c.active==1 && !excluded.done);
    uint8_t goaway[]={0,0,0,3,0,0,0,0};
    feed(&c,7,0,0,goaway,8);
    assert(excluded.done && excluded.error==-5 && c.active==0);
    assert(!nghttp2_session_check_request_allowed(c.session));
    nghttp2_session_del(c.session);
    free(a.body); free(b.body);
}
/* HPACK charge includes 32 bytes per field. A rejected block must not
 * poison the dynamic table or prevent a sibling from completing. */
static void header_limits(void) {
    h2_conn c={0};
    assert(!h2_init(&c));
    uint8_t head[]="GET / HTTP/1.1\r\nHost: example.org\r\n\r\n";
    uint8_t small[43], large[256];
    h2_stream a={.headers=small,.limit=sizeof small};
    h2_stream b={.headers=large,.limit=sizeof large};
    assert(!h2_submit(&c,&a,head,sizeof head-1));
    assert(!h2_submit(&c,&b,head,sizeof head-1));
    const uint8_t *wire;
    while (nghttp2_session_mem_send2(c.session,&wire)>0) {}
    feed(&c,4,0,0,NULL,0);
    uint8_t fields[]={0x88,0x40,1,'x',1,'y'};
    feed(&c,1,5,1,fields,sizeof fields);
    assert(a.error==-3);
    uint8_t interim[]={8,3,'1','0','3'};
    feed(&c,1,4,3,interim,sizeof interim);
    assert(!b.ready);
    uint8_t indexed=0xbe;
    feed(&c,1,1,3,fields,1);
    assert(!b.ready);
    feed(&c,9,4,3,&indexed,1);
    assert(b.done && b.ready && !b.error && b.status==200);
    assert(b.used==6 && !memcmp(large,"x: y\r\n",6));

    /* Keep the frame-count bound even when the sender fragments a block. */
    h2_stream d={.headers=large,.limit=sizeof large};
    assert(!h2_submit(&c,&d,head,sizeof head-1));
    while (nghttp2_session_mem_send2(c.session,&wire)>0) {}
    feed(&c,1,0,d.id,fields,1);
    for (int i=0;i<8;i++) feed(&c,9,0,d.id,NULL,0);
    uint8_t ninth[]={0,0,0,9,4,0,0,0,(uint8_t)d.id};
    assert(nghttp2_session_mem_recv2(c.session,ninth,sizeof ninth)==NGHTTP2_ERR_TOO_MANY_CONTINUATIONS);
    nghttp2_session_del(c.session);
}

static void server_streams(void) {
    h2_server server={0};
    assert(!h2_server_init(&server,256,4));
    h2_conn *c=&server.conn;
    const uint8_t *wire;
    while (nghttp2_session_mem_send2(c->session,&wire)>0) {}
    assert(nghttp2_session_mem_recv2(c->session,(const uint8_t *)NGHTTP2_CLIENT_MAGIC,24)==24);
    feed(c,4,0,0,NULL,0);
    /* POST, https, /, literal authority. Keep stream 1 half open. */
    uint8_t block[]={0x83,0x87,0x84,1,3,'a','.','b'};
    feed(c,1,4,1,block,sizeof block);
    feed(c,1,5,3,block,sizeof block);
    h2_incoming *a=server.slots[0], *b=server.slots[1];
    assert(a && b && a->io.ready && b->io.ready && !a->eof && b->eof);
    uint8_t chunk[16384]={9};
    for (int i=0;i<4;i++) feed(c,0,0,1,chunk,i==3?16383:16384);
    assert(a->io.size==H2_WINDOW);
    while (nghttp2_session_mem_send2(c->session,&wire)>0)
        assert(wire[3]!=8 || wire[8]!=1);
    assert(h2_consume(&a->io,chunk,sizeof chunk)==16384);
    assert(h2_consume(&a->io,chunk,sizeof chunk)==16384);
    int credit=0;
    while (nghttp2_session_mem_send2(c->session,&wire)>0)
        if (wire[3]==8 && wire[8]==1) credit++;
    assert(credit);
    h2_discard_input(a);
    assert(!a->io.body && !a->io.size);
    feed(c,0,0,1,chunk,512);
    assert(!a->io.body && !a->io.size);
    assert(h2_eq(b->path,b->path_len,"/") && h2_eq(b->method,b->method_len,"POST"));
    assert(h2_eq(b->io.headers,b->io.used,"host: a.b\r\n"));
    assert(h2_reply_field(b,(uint8_t *)"connection",10,(uint8_t *)"close",5)<0);
    assert(h2_reply_field(b,(uint8_t *)"x-test",6,(uint8_t *)"a\nb",3)<0);
    assert(!h2_reply_field(b,(uint8_t *)"X-Test",6,(uint8_t *)"ok",2));
    server.highest=3;
    server.dispatched=server.maximum;
    b->dispatched=1;
    server.pending=1;
    b->streaming=1;
    assert(!h2_server_reply(b,201,NULL,0));
    while (nghttp2_session_mem_send2(c->session,&wire)>0) assert(wire[3]!=0);
    assert(b->deferred);
    b->io.upload=malloc(H2_CHUNK);
    memcpy(b->io.upload,"done",4);
    b->io.length=4;
    b->finished=1;
    h2_resume_writer(b);
    int sent=0,goaway=0;
    while (nghttp2_session_mem_send2(c->session,&wire)>0) {
        if (wire[3]==0 && wire[8]==3 && (wire[4]&1)) sent++;
        if (wire[3]==7) { assert(sent==1); goaway++; }
    }
    assert(goaway==1 && sent && !server.pending && !server.slots[1]);
    uint8_t reset[]={0,0,0,8};
    feed(c,3,0,1,reset,sizeof reset);
    assert(!server.slots[0]);
    nghttp2_session_del(c->session);
}

static void peer_stream_history(void) {
    for (int test=0;test<7;test++) {
        h2_server server={0};
        assert(!h2_server_init(&server,256,128));
        h2_conn *c=&server.conn;
        const uint8_t *wire;
        while (nghttp2_session_mem_send2(c->session,&wire)>0) {}
        assert(nghttp2_session_mem_recv2(c->session,(const uint8_t *)NGHTTP2_CLIENT_MAGIC,24)==24);
        feed(c,4,0,0,NULL,0);
        uint8_t block[]={0x83,0x87,0x84,1,3,'a','.','b'}, reset[]={0,0,0,8};
        feed(c,1,4,3,block,sizeof block);
        if (test==5) {
            // A stream-level credit overflow must not tear down a sibling.
            feed(c,1,4,5,block,sizeof block);
            uint8_t update[]={0x7f,0xff,0xff,0xff};
            feed(c,8,0,3,update,4);
            int rst=0;
            while (nghttp2_session_mem_send2(c->session,&wire)>0) {
                assert(wire[3]!=7);
                if (wire[3]==3 && wire[8]==3 && wire[12]==NGHTTP2_FLOW_CONTROL_ERROR) rst++;
            }
            assert(rst==1 && !server.slots[0] && server.slots[1]);
            feed(c,3,0,5,reset,4);
            nghttp2_session_del(c->session);
            continue;
        }
        if (test==4) {
            // A local reset can cross in-flight request DATA.
            assert(!nghttp2_submit_rst_stream(c->session,0,3,NGHTTP2_CANCEL));
            while (nghttp2_session_mem_send2(c->session,&wire)>0) {}
        } else feed(c,3,0,3,reset,4);
        if (test==0 || test==4) feed(c,0,1,3,reset,4);
        if (test==1 || test==2) feed(c,1,5,test==1?3:1,block,sizeof block);
        if (test==3 || test==6) {
            uint8_t priority[5]={0,0,0,5,0};
            feed(c,2,0,test==3?0:5,priority,5);
        }
        int error=0;
        while (nghttp2_session_mem_send2(c->session,&wire)>0)
            if (wire[3]==7) error=wire[16];
        assert(error==(test==4 ? 0 : test<2 ? NGHTTP2_STREAM_CLOSED : NGHTTP2_PROTOCOL_ERROR));
        nghttp2_session_del(c->session);
    }
}

int main(void) {
    peer_stream_history();
    server_streams();
    hpack_vectors();
    upload_credit();
    multiplex();
    header_limits();
    return 0;
}
