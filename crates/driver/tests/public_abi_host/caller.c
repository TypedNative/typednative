/* Host for crates/driver/tests/public_abi.rs: reaches each exported thunk by its
   derived symbol and checks the Public ABI wire form (Phase 53 section 2.15). */
#include <stdio.h>
#include <stdlib.h>

typedef struct { unsigned char tag; int value; } OptI32;
typedef struct { unsigned char tag; unsigned char value; } OptBool;

typedef struct { unsigned char tag; union { int ok; unsigned char err; } payload; } ResHalf;
typedef struct { unsigned char tag; union { long long err; } payload; } ResCheck;
extern void half(ResHalf*, int) __asm__("tn_public.demo.logic.1.half");
extern void check(ResCheck*, int) __asm__("tn_public.demo.logic.1.check");
typedef struct { int a; long long b; } Pair;
typedef struct { unsigned char a; int b; unsigned short c; } Tri;
extern long long pair_sum(const Pair*) __asm__("tn_public.demo.logic.1.pair_sum");
extern void make_pair(Pair*, int, long long) __asm__("tn_public.demo.logic.1.make_pair");
extern void tri_next(Tri*, const Tri*) __asm__("tn_public.demo.logic.1.tri_next");
typedef struct { unsigned char ok; int n; } Flag;
typedef struct { Pair a; Pair b; } Seg;
typedef struct { int x; Flag f; } Wrap;
extern int flag_n(const Flag*) __asm__("tn_public.demo.logic.1.flag_n");
extern void make_flag(Flag*, int) __asm__("tn_public.demo.logic.1.make_flag");
extern long long seg_len(const Seg*) __asm__("tn_public.demo.logic.1.seg_len");
extern int wrap_n(const Wrap*) __asm__("tn_public.demo.logic.1.wrap_n");
typedef struct { int m; int n; } Cfg;
extern int mode_code(int) __asm__("tn_public.demo.logic.1.mode_code");
extern int next_mode(int) __asm__("tn_public.demo.logic.1.next_mode");
extern int cfg_code(const Cfg*) __asm__("tn_public.demo.logic.1.cfg_code");
extern int mode_or(const OptI32*) __asm__("tn_public.demo.logic.1.mode_or");
extern void find_mode(OptI32*, int) __asm__("tn_public.demo.logic.1.find_mode");
extern void try_mode(ResHalf*, int) __asm__("tn_public.demo.logic.1.try_mode");
typedef struct { unsigned char tag; Pair v; } OptPair;
typedef struct { unsigned char tag; union { Pair ok; unsigned char err; } payload; } ResPair;
extern long long rec_or(const OptPair*) __asm__("tn_public.demo.logic.1.rec_or");
extern void maybe_pair(OptPair*, int) __asm__("tn_public.demo.logic.1.maybe_pair");
extern int res_in(const ResHalf*) __asm__("tn_public.demo.logic.1.res_in");
extern void res_pair(ResPair*, int) __asm__("tn_public.demo.logic.1.res_pair");
extern int fill(int*, unsigned long long, int) __asm__("tn_public.demo.logic.1.fill");
typedef struct { void* ctx; void** vt; } Handle;
extern void make_counter(Handle*, int) __asm__("tn_public.demo.logic.1.make_counter");
extern int peek_it(const Handle*) __asm__("tn_public.demo.logic.1.peek_it");
extern int bump_it(const Handle*, int) __asm__("tn_public.demo.logic.1.bump_it");
typedef struct { unsigned char tag; Handle h; } OptHandle;
typedef struct { unsigned char tag; union { Handle ok; unsigned char err; } payload; } ResHandle;
extern void make_store(Handle*, int) __asm__("tn_public.demo.logic.1.make_store");
extern void maybe_store(OptHandle*, int) __asm__("tn_public.demo.logic.1.maybe_store");
extern void res_store(ResHandle*, int) __asm__("tn_public.demo.logic.1.res_store");
#define S_GET(h, out, k) ((void (*)(OptI32*, void*, int))(h).vt[1])((out), (h).ctx, (k))
#define S_ORIGIN(h, out) ((void (*)(Pair*, void*))(h).vt[2])((out), (h).ctx)
#define S_SCALED(h, p) ((long long (*)(void*, const Pair*))(h).vt[3])((h).ctx, (p))
#define S_CHECK(h, out, k) ((void (*)(ResHalf*, void*, int))(h).vt[4])((out), (h).ctx, (k))
extern int store_get(const Handle*, int) __asm__("tn_public.demo.logic.1.store_get");
extern int store_a(const Handle*) __asm__("tn_public.demo.logic.1.store_a");
extern int store_check(const Handle*, int) __asm__("tn_public.demo.logic.1.store_check");
extern long long store_scaled(const Handle*, int) __asm__("tn_public.demo.logic.1.store_scaled");

/* A Store implemented by the host: ctx is an int, the vtable is the host's own. */
static int host_drops = 0;
static void h_drop(void* c) { (void)c; host_drops++; }
static void h_get(OptI32* out, void* c, int k) { int n = *(int*)c; out->tag = (k == n); out->value = n; }
static void h_origin(Pair* out, void* c) { out->a = *(int*)c; out->b = 2; }
static long long h_scaled(void* c, const Pair* p) { return p->a + p->b + *(int*)c; }
static void h_check(ResHalf* out, void* c, int k) {
    if (k > 0) { out->tag = 0; out->payload.ok = *(int*)c + k; }
    else { out->tag = 1; out->payload.err = 7; }
}
static void h_check_bad(ResHalf* out, void* c, int k) { (void)c; (void)k; out->tag = 5; }
static void* host_vt[5] = { (void*)h_drop, (void*)h_get, (void*)h_origin, (void*)h_scaled, (void*)h_check };
static void* host_vt_bad[5] = { (void*)h_drop, (void*)h_get, (void*)h_origin, (void*)h_scaled, (void*)h_check_bad };
static int cb_double(int x) { return x * 2; }
static unsigned char cb_positive(int x) { return x > 0; }
static unsigned char cb_bad_bool(int x) { (void)x; return 2; }
extern int apply(int (*)(int), int) __asm__("tn_public.demo.logic.1.apply");
extern int (*chooser(void))(int) __asm__("tn_public.demo.logic.1.chooser");
extern int gate(unsigned char (*)(int), int) __asm__("tn_public.demo.logic.1.gate");
extern void tn_gc_init(void*);
extern void tn_gc_collect(void);
#define BUMP(h, by) ((int (*)(void*, int))(h).vt[1])((h).ctx, (by))
#define PEEK(h) ((int (*)(void*))(h).vt[2])((h).ctx)
#define READY(h) ((unsigned char (*)(void*))(h).vt[3])((h).ctx)
#define DROP(h) ((void (*)(void*))(h).vt[0])((h).ctx)
extern unsigned char both(unsigned char, unsigned char) __asm__("tn_public.demo.logic.1.both");
extern int add(int, int) __asm__("tn_public.demo.logic.1.add");
extern int total(const int*, unsigned long long) __asm__("tn_public.demo.logic.1.total");
extern int or_zero(const OptI32*) __asm__("tn_public.demo.logic.1.or_zero");
extern void positive(OptI32*, int) __asm__("tn_public.demo.logic.1.positive");
extern void flip(OptBool*, const OptBool*) __asm__("tn_public.demo.logic.1.flip");

static int sink_total, sink_releases;
static int sink_put(void* c, int v) { (void)c; sink_total += v; return sink_total; }
static void sink_release(void* c) { (void)c; sink_releases++; }
static void sink_drop(void* c) { (void)c; }
static void* sink_vt[3] = { (void*)sink_drop, (void*)sink_put, (void*)sink_release };
extern void make_sink(Handle*, int) __asm__("tn_public.demo.logic.1.make_sink");
extern void make_keeper(Handle*) __asm__("tn_public.demo.logic.1.make_keeper");
extern int sink_scope(const Handle*, int) __asm__("tn_public.demo.logic.1.sink_scope");
extern void keeper_keep(const Handle*, const Handle*) __asm__("tn_public.demo.logic.1.keeper_keep");
extern int keeper_put(const Handle*, int) __asm__("tn_public.demo.logic.1.keeper_put");
extern void keeper_release(const Handle*) __asm__("tn_public.demo.logic.1.keeper_release");
extern void keeper_forget(const Handle*) __asm__("tn_public.demo.logic.1.keeper_forget");
extern void tn_public_drain_leaks_v1(void);

extern int index_of(int) __asm__("tn_public.demo.logic.1.index_of");
extern int trap_with_live_value(int) __asm__("tn_public.demo.logic.1.trap_with_live_value");

int main(int argc, char** argv) {
    int gc_base;
    tn_gc_init(&gc_base);
    if (argc > 1) {
        char mode = argv[1][0];
        if (mode == 'd') { printf("%d\n", trap_with_live_value(7)); return 0; }
        if (mode == 'D') { printf("%d\n", trap_with_live_value(1)); return 0; }
        if (mode == 'i') { printf("%d\n", index_of(7)); return 0; }
        if (mode == 'n') { printf("%d\n", total(0, 3)); return 0; }
        if (mode == 't') { printf("%d\n", or_zero(&(OptI32){2, 0})); return 0; }
        if (mode == 'f') { Flag f = { 2, 5 }; printf("%d\n", flag_n(&f)); return 0; }
        if (mode == 'w') { Wrap w = { 1, { 3, 5 } }; printf("%d\n", wrap_n(&w)); return 0; }
        if (mode == 'e') { printf("%d\n", mode_code(3)); return 0; }
        if (mode == 'g') { Cfg c = { 6, 1 }; printf("%d\n", cfg_code(&c)); return 0; }
        if (mode == 'm') { printf("%d\n", mode_or(&(OptI32){1, 3})); return 0; }
        if (mode == 'p') { OptPair o = { 2, { 1, 1 } }; printf("%lld\n", rec_or(&o)); return 0; }
        if (mode == 'z') { printf("%d\n", fill(0, 3, 1)); return 0; }
        if (mode == 'v') { Handle b = { &gc_base, 0 }; printf("%d", peek_it(&b)); return 0; }
        if (mode == 'k') { int n = 1; Handle b = { &n, host_vt_bad }; printf("%d", store_check(&b, 3)); return 0; }
        if (mode == 'x') { Handle g; Handle b; make_counter(&g, 1); b.ctx = 0; b.vt = g.vt; printf("%d", peek_it(&b)); return 0; }
        if (mode == 'c') { printf("%d", apply(0, 1)); return 0; }
        if (mode == 'b') { printf("%d", gate(cb_bad_bool, 1)); return 0; }
        if (mode == 'r') { printf("%lld\n", pair_sum(0)); return 0; }
        if (mode == 'o') { OptBool b; flip(&b, &(OptBool){1, 2}); printf("%d\n", b.value); return 0; }
        printf("%d\n", both(2, 1));
        return 0;
    }
    if (both(1, 1) != 1 || both(1, 0) != 0 || both(0, 0) != 0) return 1;
    if (add(40, 2) != 42) return 2;
    if (index_of(1) != 20) return 2;
    { int xs[3] = {1, 2, 3}; if (total(xs, 3) != 6 || total(0, 0) != 0) return 3; }
    if (or_zero(&(OptI32){1, 5}) != 5 || or_zero(&(OptI32){0, 99}) != 0) return 4;
    {
        OptI32 o;
        positive(&o, 7);
        if (o.tag != 1 || o.value != 7) return 5;
        positive(&o, -3);
        if (o.tag != 0) return 6;
    }
    {
        OptBool b;
        flip(&b, &(OptBool){1, 1});
        if (b.tag != 1 || b.value != 1) return 7;
        flip(&b, &(OptBool){0, 0});
        if (b.tag != 0) return 8;
    }
    {
        ResHalf h;
        ResCheck k;
        half(&h, 8);
        if (h.tag != 0 || h.payload.ok != 4) return 9;
        half(&h, 7);
        if (h.tag != 1 || h.payload.err != 1) return 10;
        check(&k, -1);
        if (k.tag != 1 || k.payload.err != -1) return 11;
        check(&k, 3);
        if (k.tag != 0) return 12;
    }
    {
        Pair p = { 7, 5000000000LL };
        Pair q;
        Tri t = { 1, 2, 3 };
        Tri u;
        if (pair_sum(&p) != 5000000007LL) return 13;
        make_pair(&q, -3, 42);
        if (q.a != -3 || q.b != 42) return 14;
        tri_next(&u, &t);
        if (u.a != 2 || u.b != 3 || u.c != 4) return 15;
    }
    {
        Flag f = { 1, 9 };
        Flag g;
        Seg s = { { 1, 10 }, { 2, 35 } };
        Wrap w = { 4, { 1, 6 } };
        Wrap z = { 4, { 0, 6 } };
        if (flag_n(&f) != 9) return 17;
        f.ok = 0;
        if (flag_n(&f) != 0) return 18;
        make_flag(&g, 3);
        if (g.ok != 1 || g.n != 3) return 19;
        make_flag(&g, -3);
        if (g.ok != 0 || g.n != -3) return 20;
        if (seg_len(&s) != 25 || sizeof(Seg) != 32) return 21;
        if (wrap_n(&w) != 10 || wrap_n(&z) != -1) return 22;
    }
    {
        Cfg a = { 5, 11 };
        Cfg b = { 7, 11 };
        if (mode_code(0) != 0 || mode_code(5) != 1 || mode_code(7) != 2) return 23;
        if (next_mode(0) != 5 || next_mode(5) != 7 || next_mode(7) != 0) return 24;
        if (cfg_code(&a) != 11 || cfg_code(&b) != -1) return 25;
    }
    {
        OptI32 o;
        ResHalf r;
        if (mode_or(&(OptI32){1, 5}) != 1 || mode_or(&(OptI32){1, 7}) != 2 || mode_or(&(OptI32){0, 99}) != 0) return 26;
        find_mode(&o, 5);
        if (o.tag != 1 || o.value != 5) return 27;
        find_mode(&o, 1);
        if (o.tag != 0) return 28;
        try_mode(&r, 7);
        if (r.tag != 0 || r.payload.ok != 7) return 29;
        try_mode(&r, 1);
        if (r.tag != 1 || r.payload.err != 1) return 30;
    }
    {
        OptPair op;
        ResPair rp;
        ResHalf ri = { 0 };
        if (rec_or(&(OptPair){ 1, { 1, 40 } }) != 40 || rec_or(&(OptPair){ 0, { 9, 9 } }) != 0) return 31;
        maybe_pair(&op, 3);
        if (op.tag != 1 || op.v.a != 3 || op.v.b != 30 || sizeof(OptPair) != 24) return 32;
        maybe_pair(&op, 0);
        if (op.tag != 0) return 33;
        ri.tag = 0; ri.payload.ok = 17;
        if (res_in(&ri) != 17) return 34;
        ri.tag = 1; ri.payload.err = 3;
        if (res_in(&ri) != -1) return 35;
        res_pair(&rp, 4);
        if (rp.tag != 0 || rp.payload.ok.a != 4 || rp.payload.ok.b != 8) return 36;
        res_pair(&rp, -1);
        if (rp.tag != 1 || rp.payload.err != 9) return 37;
    }
    {
        int buf[3] = { 0, 0, 7 };
        if (fill(buf, 3, 10) != 1 || buf[0] != 10 || buf[1] != 11 || buf[2] != 7) return 38;
        if (fill(buf, 1, 20) != 0 || buf[0] != 10) return 39;
    }
    {
        Handle h, t;
        make_counter(&h, 100);
        for (int i = 0; i < 300; i++) {
            make_counter(&t, i);
            DROP(t);
            if (i % 50 == 0) tn_gc_collect();
        }
        tn_gc_collect();
        if (PEEK(h) != 100 || !READY(h)) return 40;
        if (BUMP(h, 5) != 105 || PEEK(h) != 105) return 41;
        DROP(h);
        tn_gc_collect();
    }
    {
        Handle h2;
        make_counter(&h2, 10);
        if (peek_it(&h2) != 10) return 42;
        if (bump_it(&h2, 4) != 14 || PEEK(h2) != 14) return 43;
        DROP(h2);
    }
    {
        Handle s;
        OptHandle oh;
        ResHandle rh;
        OptI32 g;
        Pair o;
        Pair in = { 4, 100 };
        ResHalf rc;
        make_store(&s, 9);
        S_GET(s, &g, 9);
        if (g.tag != 1 || g.value != 9) return 44;
        S_GET(s, &g, 1);
        if (g.tag != 0) return 45;
        S_ORIGIN(s, &o);
        if (o.a != 9 || o.b != 2) return 46;
        if (S_SCALED(s, &in) != 104) return 47;
        S_CHECK(s, &rc, 3);
        if (rc.tag != 0 || rc.payload.ok != 12) return 48;
        S_CHECK(s, &rc, 0);
        if (rc.tag != 1 || rc.payload.err != 7) return 49;
        DROP(s);
        maybe_store(&oh, 6);
        if (oh.tag != 1) return 50;
        S_GET(oh.h, &g, 6);
        if (g.tag != 1 || g.value != 6) return 51;
        DROP(oh.h);
        maybe_store(&oh, 0);
        if (oh.tag != 0) return 52;
        res_store(&rh, 8);
        if (rh.tag != 0) return 53;
        S_ORIGIN(rh.payload.ok, &o);
        if (o.a != 8) return 54;
        DROP(rh.payload.ok);
        res_store(&rh, 0);
        if (rh.tag != 1 || rh.payload.err != 5) return 55;
        tn_gc_collect();
    }
    {
        int n = 9;
        Handle hs = { &n, host_vt };
        if (store_get(&hs, 9) != 9 || store_get(&hs, 1) != -1) return 56;
        if (store_a(&hs) != 9) return 57;
        if (store_check(&hs, 3) != 12 || store_check(&hs, 0) != -1) return 58;
        if (store_scaled(&hs, 4) != 23) return 59;
        if (host_drops != 0) return 60;
    }
    {
        int (*next)(int);
        if (apply(cb_double, 21) != 42) return 61;
        next = chooser();
        if (next == 0 || next(4) != 5) return 62;
        if (gate(cb_positive, 3) != 1 || gate(cb_positive, -3) != 0) return 63;
    }
    {
        /* Phase 53 section 2.24: a host object handed over by `move`. */
        Handle s = { &sink_total, sink_vt };
        Handle k, own;
        make_keeper(&k);
        /* held for the duration of one call, released by the library's struct Drop */
        if (sink_scope(&s, 5) != 5) return 64;
        if (sink_releases != 1) return 65;
        /* kept past the call: not released until the library says so */
        keeper_keep(&k, &s);
        if (sink_releases != 1) return 66;
        if (keeper_put(&k, 3) != 8) return 67;
        keeper_release(&k);
        if (sink_releases != 2) return 68;
        keeper_release(&k);
        if (sink_releases != 2) return 69;
        /* lost without release: queued by the collector, run outside it */
        keeper_keep(&k, &s);
        keeper_forget(&k);
        tn_gc_collect();
        if (sink_releases != 2) return 70;
        tn_public_drain_leaks_v1();
        if (sink_releases != 3) return 71;
        tn_public_drain_leaks_v1();
        if (sink_releases != 3) return 72;
        /* an object of this library comes back: the host's pin is given up */
        make_sink(&own, 4);
        if (sink_scope(&own, 6) != 10) return 73;
        tn_gc_collect();
        DROP(k);
    }
    return 0;
}
