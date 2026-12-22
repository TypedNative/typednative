#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <stdio.h>
#include <inttypes.h>
#include <string.h>
#include <stdatomic.h>

extern uint64_t perf_case(void), perf_n(void), perf_rounds(void), perf_width(void), perf_hint(void);
extern uint64_t perf_now(void), perf_peak(void);
extern void perf_opaque(void *);
#ifdef PERF_COUNTERS
static _Atomic uint64_t allocations, releases;
#define COUNT_ALLOC() atomic_fetch_add_explicit(&allocations, 1, memory_order_relaxed)
#define COUNT_FREE() atomic_fetch_add_explicit(&releases, 1, memory_order_relaxed)
#define READ_ALLOCS() atomic_load_explicit(&allocations, memory_order_relaxed)
#define READ_FREES() atomic_load_explicit(&releases, memory_order_relaxed)
#else
#define COUNT_ALLOC() ((void)0)
#define COUNT_FREE() ((void)0)
#define READ_ALLOCS() UINT64_C(0)
#define READ_FREES() UINT64_C(0)
#endif
static uint64_t a0, f0, t0, elapsed, measured_a, measured_f;
static uint64_t *cycles;
static void fail(void) { fputs("invalid benchmark input\n", stderr); abort(); }
/* Match TN/Rust checked payload arithmetic, including reductions. */
static uint64_t checked_add(uint64_t a,uint64_t b) {uint64_t x; if(__builtin_add_overflow(a,b,&x)) fail(); return x;}
static uint64_t checked_mul(uint64_t a,uint64_t b) {uint64_t x; if(__builtin_mul_overflow(a,b,&x)) fail(); return x;}

static size_t bytes(size_t n, size_t size) { if (size && n > SIZE_MAX / size) fail(); return n * size; }
static void *allocate(size_t n, size_t size) {
    bytes(n, size);
    if (!n) return NULL;
    void *p = malloc(bytes(n, size)); if (!p) fail();
    COUNT_ALLOC(); return p;
}
static void *allocate_zeroed(size_t n, size_t size) {
    bytes(n, size); if (!n) return NULL;
    void *p = calloc(n, size); if (!p) fail();
    COUNT_ALLOC(); return p;
}
static void release(void *p) {
    if (p) { COUNT_FREE(); free(p); }
}
static void begin(void) {
    a0 = READ_ALLOCS();
    f0 = READ_FREES(); t0 = perf_now();
}
static void end(void) {
    elapsed = perf_now() - t0;
    measured_a = READ_ALLOCS()-a0;
    measured_f = READ_FREES()-f0;
}

/* Match Array.grow_to: minimum four slots, then double until need fits. */
typedef struct { void *data; size_t len, cap, size; } Buffer;
static Buffer buffer(size_t cap, size_t size) {
    bytes(cap, size); Buffer b = {allocate(cap, size), 0, cap, size}; return b;
}
static void push(Buffer *b, const void *value) {
    if (b->len == b->cap) {
        size_t cap = b->cap < 4 ? 4 : b->cap;
        while (cap <= b->len) { if (cap > SIZE_MAX/2) fail(); cap *= 2; }
        int had_storage = b->data != NULL;
        void *p = realloc(b->data, bytes(cap, b->size)); if (!p) fail();
        COUNT_ALLOC();
        if (had_storage) COUNT_FREE();
        b->data = p; b->cap = cap;
    }
    memcpy((char *)b->data + bytes(b->len, b->size), value, b->size); b->len++;
}
static void destroy(Buffer b) { release(b.data); }
static uint64_t sum(const uint64_t *p, size_t n) { uint64_t s=0; for(size_t i=0;i<n;i++) s=checked_add(s,(p[i])); return s; }
static uint64_t indexed(const uint64_t *p,size_t len,size_t i) { if(i>=len) fail(); return p[i]; }

/* Concrete record types keep the copy/optional/result representation honest. */
#define RECORD_IMPL(W) \
typedef struct { uint64_t word[W]; } Record##W; \
typedef struct { int present; Record##W value; } Optional##W; \
typedef struct { int error; Record##W value; } Result##W; \
static Record##W direct##W(Record##W *p,size_t n,size_t i) { if(i>=n) fail(); return p[i]; } \
static Optional##W optional##W(Record##W *p,size_t n,size_t i) { \
    Optional##W x={0}; if(i<n) { x.present=1; x.value=p[i]; } return x; } \
static Result##W result##W(Record##W *p,size_t n,size_t i) { \
    Result##W x={0}; if(i>=n) x.error=1; else x.value=p[i]; return x; } \
static uint64_t records##W(size_t n,size_t r,uint64_t which) { \
    Record##W *p=allocate(n,sizeof(*p)); \
    for(size_t i=0;i<n;i++) for(size_t j=0;j<W;j++) p[i].word[j]=(i+j)%251; \
    if(optional##W(p,n,n).present || !result##W(p,n,n).error) fail(); \
    begin(); \
    for(size_t round=0;round<r;round++) { \
        perf_opaque(p); \
        for(size_t i=0;i<n;i++) { Record##W x; \
            if(which==6) x=direct##W(p,n,i); \
            else if(which==7) { Optional##W o=optional##W(p,n,i); if(!o.present) fail(); x=o.value; } \
            else { Result##W o=result##W(p,n,i); if(o.error) fail(); x=o.value; } \
            x.word[0]=checked_add(x.word[0],1); p[i]=x; \
        } \
    } \
    perf_opaque(p); uint64_t s=0; \
    for(size_t i=0;i<n;i++) s=checked_add(s,(sum(p[i].word,W))); \
    end(); \
    if(optional##W(p,n,n).present || !result##W(p,n,n).error) fail(); \
    for(size_t i=0;i<n;i++) for(size_t j=0;j<W;j++) \
        if(p[i].word[j] != (i+j)%251 + (j==0?(uint64_t)r:0)) fail(); \
    release(p); return s; \
}
#define GROWING_IMPL(W) \
static uint64_t growing##W(size_t n,size_t r,uint64_t which) { \
    uint64_t s=0; begin(); \
    for(size_t round=0;round<r;round++) { \
        Buffer b=buffer(which==9?0:which==10?n:n/8,sizeof(Record##W)); \
        for(size_t i=0;i<n;i++) { Record##W x; for(size_t j=0;j<W;j++) x.word[j]=i%251; push(&b,&x); } \
        perf_opaque(b.data); Record##W *p=b.data; \
        for(size_t i=0;i<n;i++) s=checked_add(s,(sum(p[i].word,W))); destroy(b); \
    } end(); return s; \
}
typedef struct { uint64_t word[1]; } Record1;
RECORD_IMPL(2)
RECORD_IMPL(8)
RECORD_IMPL(32)
RECORD_IMPL(128)
GROWING_IMPL(1)
GROWING_IMPL(8)

typedef struct { uint64_t x,y; } Component;
typedef struct { size_t p,v; } Pair;
typedef struct { Buffer sparse, entities, dense; } Set;
typedef struct { Set position, velocity; } World;
static Set set_new(size_t n,size_t components,int reserve) {
    Set s={buffer(reserve?n:0,sizeof(size_t)),buffer(reserve?components:0,sizeof(size_t)),
           buffer(reserve?components:0,sizeof(Component))}; return s;
}
static void insert(Set *s,size_t e,Component value,size_t sentinel) {
    while(s->sparse.len<=e) push(&s->sparse,&sentinel);
    ((size_t *)s->sparse.data)[e]=s->dense.len;
    push(&s->entities,&e); push(&s->dense,&value);
}
static World world_new(size_t n,int reserve) {
    World w={set_new(n,n,reserve),set_new(n,n/2+n%2,reserve)};
    for(size_t i=0;i<n;i++) {
        Component p={i,checked_mul(2,(uint64_t)i)}; insert(&w.position,i,p,n);
        if(i%2==0) { Component v={3,4}; insert(&w.velocity,i,v,n); }
    } return w;
}
static void set_drop(Set s) { destroy(s.sparse); destroy(s.entities); destroy(s.dense); }
static void world_drop(World w) { set_drop(w.position); set_drop(w.velocity); }
static Buffer plan(World *w,int reserve) {
    Buffer b=buffer(reserve?w->velocity.dense.len:0,sizeof(Pair));
    for(size_t v=0;v<w->velocity.entities.len;v++) {
        size_t e=((size_t *)w->velocity.entities.data)[v];
        if(e<w->position.sparse.len) {
            size_t p=((size_t *)w->position.sparse.data)[e];
            if(p<w->position.dense.len && ((size_t *)w->position.entities.data)[p]==e) {
                Pair pair={p,v}; push(&b,&pair);
            }
        }
    } return b;
}
static void expose(World *w,Buffer *q) {
    perf_opaque(w->position.dense.data); perf_opaque(w->velocity.dense.data);
    if(q) perf_opaque(q->data);
}
static uint64_t position_sum(World *w) {
    uint64_t s=0; Component *p=w->position.dense.data;
    for(size_t i=0;i<w->position.dense.len;i++) s=checked_add(s,(checked_add(p[i].x,p[i].y)));
    return s;
}
static void update(World *w,Buffer *q) {
    Component *p=w->position.dense.data,*v=w->velocity.dense.data; Pair *pairs=q->data;
    for(size_t i=0;i<q->len;i++) { Pair a=pairs[i]; p[a.p].x=checked_add(p[a.p].x,v[a.v].x); p[a.p].y=checked_add(p[a.p].y,v[a.v].y); }
}
typedef struct { uint64_t *data; size_t count; } Owned;
static void fill(Owned *x,size_t n) {
    x->data=allocate(n,sizeof(uint64_t)); x->count=n;
    for(size_t i=0;i<n;i++) x->data[i]=i%251;
}
static Owned factory(size_t n) { Owned x={0}; fill(&x,n); return x; }
typedef struct { uint64_t value; } Leaf;
typedef struct { uint64_t *payload; Leaf *leaf; } Root;
static void root_drop(Root *x) { release(x->payload); release(x->leaf); release(x); }

static uint64_t work(uint64_t c,size_t n,size_t r,size_t width,uint64_t hint) {
    uint64_t s=0;
    if(c>=1 && c<=5) {
        uint64_t *p=allocate(n,sizeof(*p)); for(size_t i=0;i<n;i++) p[i]=i%251;
        uint64_t *captured=p;
        begin();
        for(size_t round=0;round<r;round++) {
            perf_opaque(p);
            if(c<=2) for(size_t i=0;i<n;i++) s=checked_add(s,(c==1?indexed(p,n,i):captured[i]));
            else if(c<=4) { uint64_t *view=c==3?p:captured; for(size_t i=0;i<n;i++) {
                if(c==3 && i>=n) fail();
                view[i]=checked_add(view[i],1);
            } }
            else { Buffer out=buffer(n,sizeof(uint64_t));
                for(size_t i=0;i<n;i++) if(p[i]%2==0) push(&out,&p[i]);
                perf_opaque(out.data); s=checked_add(s,(sum(out.data,out.len))); destroy(out); }
        }
        if(c==3 || c==4) { perf_opaque(p); s=sum(p,n); }
        end();
        if(c==3 || c==4) for(size_t i=0;i<n;i++) if(p[i] != i%251+(uint64_t)r) fail();
        release(p); return s;
    }
    if(c>=6 && c<=8) {
        switch(width) { case 2:return records2(n,r,c); case 8:return records8(n,r,c);
        case 32:return records32(n,r,c); case 128:return records128(n,r,c); default:fail(); }
    }
    if(c>=9 && c<=11) {
        if(width==1) return growing1(n,r,c); if(width==8) return growing8(n,r,c); fail();
    }
    if(c==12) {
        begin();
        for(size_t round=0;round<r;round++) {
            uint64_t **owners=allocate(n,sizeof(*owners));
            for(size_t i=0;i<n;i++) { owners[i]=allocate(width,sizeof(uint64_t));
                for(size_t j=0;j<width;j++) owners[i][j]=i%251; }
            perf_opaque(owners);
            for(size_t i=0;i<n;i++) s=checked_add(s,(sum(owners[i],width)));
            for(size_t i=0;i<n;i++) release(owners[i]);
            release(owners);
        } end(); return s;
    }
    if(c==13 || c==14) {
        size_t len=bytes(n,12); unsigned char *input=allocate(len,1);
        for(size_t i=0;i<n;i++) memcpy(input+12*i,"123,456,789\n",12);
        if(hint==1 && len) input[0]='x';
        begin();
        for(size_t round=0;round<r;round++) {
            perf_opaque(input); Buffer out=buffer(c==14?bytes(n,3):0,sizeof(uint64_t));
            uint64_t value=0; int digit=0; size_t parsed=0;
            for(size_t i=0;i<len;i++) {
                unsigned char ch=input[i];
                if(ch>='0' && ch<='9') { if(value>(UINT64_MAX-(ch-'0'))/10) fail(); value=value*10+ch-'0'; digit=1; }
                else if((ch==',' || ch=='\n') && digit) {
                    const uint64_t expected[3]={123,456,789};
                    if(value!=expected[parsed%3] || ch!=(parsed%3==2?'\n':',')) fail();
                    parsed++;
                    if(c==14) push(&out,&value); else s=checked_add(s,(value)); value=0; digit=0;
                } else fail();
            }
            if(digit || parsed!=bytes(n,3)) fail();
            if(c==14) { perf_opaque(out.data); s=checked_add(s,(sum(out.data,out.len))); }
            destroy(out);
        } end(); release(input); return s;
    }
    if(c==15 || c==16) {
        begin();
        for(size_t round=0;round<r;round++) {
            Owned x={0}; if(c==15) x=factory(n); else fill(&x,n);
            perf_opaque(x.data); s=checked_add(s,(sum(x.data,x.count))); release(x.data);
        } end(); return s;
    }
    if(c==17) {
        begin();
        for(size_t round=0;round<r;round++) {
            uint64_t start=perf_now(); Buffer roots=buffer(n,sizeof(Root *));
            for(size_t i=0;i<n;i++) {
                Root *x=allocate(1,sizeof(*x)); x->leaf=allocate(1,sizeof(Leaf)); x->leaf->value=i%251;
                x->payload=allocate(width,sizeof(uint64_t));
                for(size_t j=0;j<width;j++) x->payload[j]=i%251;
                perf_opaque(&x);
                if(i%100<hint) push(&roots,&x); else root_drop(x);
            }
            perf_opaque(roots.data);
            for(size_t i=0;i<roots.len;i++) {
                Root *x=((Root **)roots.data)[i];
                s=checked_add(s,(checked_add(sum(x->payload,width),x->leaf->value)));
            }
            for(size_t i=0;i<roots.len;i++) root_drop(((Root **)roots.data)[i]);
            destroy(roots); cycles[round]=perf_now()-start;
        } end(); return s;
    }
    if(c>=18 && c<=21) {
        if(c==19 || c==20) {
            World w=world_new(n,hint==1); Buffer q=plan(&w,hint==1); begin();
            for(size_t round=0;round<r;round++) {
                expose(&w,&q);
                if(c==20) update(&w,&q);
                else { Pair *pairs=q.data; Component *p=w.position.dense.data,*v=w.velocity.dense.data;
                    for(size_t i=0;i<q.len;i++) { Pair a=pairs[i]; s=checked_add(s,(checked_add(checked_add(checked_add(p[a.p].x,p[a.p].y),v[a.v].x),v[a.v].y))); } }
            }
            if(c==20) { expose(&w,&q); s=position_sum(&w); }
            end();
            if(c==20) {
                Component *p=w.position.dense.data;
                for(size_t i=0;i<n;i++) {
                    uint64_t rounds=i%2==0?(uint64_t)r:0;
                    if(p[i].x!=(uint64_t)i+3*rounds || p[i].y!=checked_mul(2,(uint64_t)i)+4*rounds) fail();
                }
            }
            destroy(q); world_drop(w);
        } else {
            begin();
            for(size_t round=0;round<r;round++) {
                World w=world_new(n,hint==1);
                if(c==21) { Buffer q=plan(&w,hint==1); expose(&w,&q); update(&w,&q);
                    expose(&w,&q); s=checked_add(s,(position_sum(&w))); destroy(q); }
                else { expose(&w,NULL); s=checked_add(s,(position_sum(&w))); }
                world_drop(w);
            } end();
        } return s;
    }
    fail(); return 0;
}
int main(void) {
    uint64_t c=perf_case(); size_t n=(size_t)perf_n(),r=(size_t)perf_rounds(),w=(size_t)perf_width();
    cycles=allocate_zeroed(c==17?r:0,sizeof(uint64_t));
    uint64_t checksum=work(c,n,r,w,perf_hint());
    if(c==17) for(size_t i=0;i<r;i++) printf("cycle_ns=%" PRIu64 "\n",cycles[i]);
    printf("checksum=%" PRIu64 " ns=%" PRIu64 " allocs=%" PRIu64 " frees=%" PRIu64 " rss=%" PRIu64 "\n",
           checksum,elapsed,measured_a,measured_f,perf_peak());
    release(cycles); return 0;
}
