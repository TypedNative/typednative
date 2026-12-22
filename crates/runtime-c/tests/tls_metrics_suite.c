/* Reuse the existing pump/assertions without changing the engine suite. */
static atomic_ulong gc_brackets;
typedef struct metrics_step { size_t calls,brackets,verify_runs,handshake_bytes,certificates; double maximum; } metrics_step;
static metrics_step metrics_steps[2][3];
static double metrics_token_seen,metrics_stop_max;
static size_t metrics_stops;
static int64_t metrics_step_call(int64_t handle,int op,uintptr_t p,uintptr_t n) {
    tn_context *c=tn_ctx(handle);
    int role=c && c->config->material->base.kind==2;
    unsigned long before=atomic_load(&gc_brackets);
    size_t verifies=c ? c->budget_verify_runs : 0;
    double start=metrics_now(); metrics_token_seen=0;
    int64_t r=op==0 ? tn_tls_handshake(handle) : op==1 ? tn_tls_read(handle,n) : tn_tls_write(handle,p,n);
    double end=metrics_now(),elapsed=end-start;
    metrics_step *s=&metrics_steps[role][op];
    s->calls++; s->brackets+=atomic_load(&gc_brackets)-before;
    if(elapsed>s->maximum) s->maximum=elapsed;
    if(c) {
        size_t runs=c->budget_verify_runs-verifies;
        if(runs>s->verify_runs) s->verify_runs=runs;
        if(c->handshake_bytes>s->handshake_bytes) s->handshake_bytes=c->handshake_bytes;
        if(c->cert_count>s->certificates) s->certificates=c->cert_count;
    }
    if(r==-4 && metrics_token_seen) {
        double stop=end-metrics_token_seen;
        if(stop>metrics_stop_max) metrics_stop_max=stop;
        metrics_stops++;
    }
    return r;
}
#define tn_tls_handshake(h) metrics_step_call(h,0,0,0)
#define tn_tls_read(h,n) metrics_step_call(h,1,0,n)
#define tn_tls_write(h,...) metrics_step_call(h,2,__VA_ARGS__)
#define tn_cancel_is_set metrics_fake_cancel
#define main metrics_engine_main
#include "tls_engine_suite.c"
#undef main
#undef tn_cancel_is_set
int64_t tn_cancel_is_set(int64_t token) {
    int64_t r=metrics_fake_cancel(token);
    if(r && !metrics_token_seen) metrics_token_seen=metrics_now();
    return r;
}

static tls_pair metrics_rsa_pair(void) {
    int64_t root=tn_tls_trust_new(1,BYTES(metrics_root));
    int64_t identity=tn_tls_identity_new(1,BYTES(metrics_chain),BYTES(metrics_key));
    CHECK(root>0 && identity>0);
    CHECK(EVP_PKEY_get_bits(((tn_material *)(uintptr_t)identity)->key)==4096);
    CHECK(sk_X509_num(((tn_material *)(uintptr_t)identity)->chain)==16);
    unsigned char alpn[]={2,'t','n'};
    int64_t cc=tn_tls_client_config(root,(uintptr_t)"localhost",9,T2025,(uintptr_t)alpn,sizeof alpn);
    int64_t sc=tn_tls_server_config(identity,T2025,(uintptr_t)alpn,sizeof alpn);
    CHECK(cc>0 && sc>0);
    tls_pair p={tn_tls_context_new(cc),tn_tls_context_new(sc),3,3,0};
    CHECK(p.client>0 && p.server>0);
    tn_tls_release(root); tn_tls_release(identity); tn_tls_release(cc); tn_tls_release(sc);
    return p;
}
static void metrics_case(int kind) {
    tls_pair p=kind==2 ? metrics_rsa_pair() : pair_new(0,kind==1,0,T2025);
    handshake(&p,16384); CHECK(!p.cr && !p.sr);
    if(kind==1) CHECK(i2d_X509(SSL_get0_peer_certificate(tn_ctx(p.client)->ssl),NULL)==102797);
    if(kind==2) CHECK(sk_X509_num(SSL_get0_verified_chain(tn_ctx(p.client)->ssl))==17);
    exchange(&p,0); tls_pair reverse={p.server,p.client,0,0,0}; exchange(&reverse,0);
    orderly_close(&p); destroy(&p);
}
static void metrics_allocator_check(void) {
    size_t before=metrics_live[0],blocks=metrics_blocks[0];
    unsigned char *p=metrics_malloc(33); CHECK(p && (uintptr_t)p%_Alignof(max_align_t)==0);
    memset(p,42,33); metrics_fail_next=1;
    CHECK(!metrics_realloc(p,65,0) && p[32]==42 && metrics_live[0]==before+33);
    p=metrics_realloc(p,65,0); CHECK(p && p[32]==42);
    CHECK(!metrics_calloc(SIZE_MAX,2));
    metrics_free(p); CHECK(metrics_live[0]==before && metrics_blocks[0]==blocks);
}
static void metrics_failures(void) {
    coalesced_budget();
    metrics_fail_next=1; CHECK(tn_tls_trust_new(1,BYTES(engine_ca_pem))==-6);
    CHECK(tn_tls_trust_new(1,(uintptr_t)"bad",3)<0); ERR_clear_error();
    tls_pair p=pair_new(0,0,0,T2025); handshake(&p,16384);
    CHECK(!p.cr && !p.sr); exchange(&p,1); CHECK(tn_ctx(p.server)->poisoned); destroy(&p);
    ERR_clear_error(); CHECK(metrics_live[0]==0 && metrics_blocks[0]==0);
}
int main(void) {
    setvbuf(stdout,NULL,_IONBF,0);
    CHECK(CRYPTO_set_mem_functions(metrics_crypto_malloc,metrics_crypto_realloc,metrics_crypto_free)==1);
    CHECK(!strncmp(OpenSSL_version(OPENSSL_VERSION),"OpenSSL 3.5.9 ",14));
    printf("provider=%s provider_optimization=0 harness_optimization=2\n",OpenSSL_version(OPENSSL_VERSION));
    metrics_allocator_check();
    const char *names[]={"normal","large-102797","rsa4096-peer16"};
    for(int kind=0;kind<3;kind++) {
        metrics_case(kind); /* Allow lazy provider/algorithm initialization. */
        if(!kind) printf("cold_initialization_combined_peak_bytes=%zu\n",metrics_total_peak);
        ERR_clear_error();
        size_t baseline[2]={metrics_live[0],metrics_live[1]};
        size_t blocks[2]={metrics_blocks[0],metrics_blocks[1]};
        CHECK(baseline[0]==0 && blocks[0]==0);
        metrics_peak[0]=baseline[0]; metrics_peak[1]=baseline[1];
        metrics_total_peak=baseline[0]+baseline[1];
        memset(metrics_steps,0,sizeof metrics_steps);
        unsigned long brackets=atomic_load(&gc_brackets);
        for(int i=0;i<4;i++) {
            metrics_case(kind); ERR_clear_error();
            CHECK(metrics_live[0]==baseline[0] && metrics_live[1]==baseline[1]);
            CHECK(metrics_blocks[0]==blocks[0] && metrics_blocks[1]==blocks[1]);
        }
        printf("case=%s repeats=4 native_peak_bytes=%zu provider_peak_bytes=%zu combined_peak_bytes=%zu provider_warm_live_bytes=%zu final_native_live_bytes=%zu gc_brackets=%lu\n",
            names[kind],metrics_peak[0],metrics_peak[1],metrics_total_peak,baseline[1],metrics_live[0],atomic_load(&gc_brackets)-brackets);
        for(int role=0;role<2;role++) for(int op=0;op<3;op++) {
            metrics_step *s=&metrics_steps[role][op];
            CHECK(s->calls && s->brackets && s->maximum>0);
            printf("role=%s op=%s calls=%zu gc_brackets=%zu max_step_ms=%.6f max_x509_runs_per_step=%zu cumulative_handshake_bytes=%zu peer_certificates=%zu\n",
                role ? "server" : "client",op==0 ? "handshake" : op==1 ? "read" : "write",s->calls,s->brackets,s->maximum*1000,s->verify_runs,s->handshake_bytes,s->certificates);
        }
    }
    /* Warm failure-only caches, then require exact byte AND allocation balance. */
    metrics_failures();
    size_t failure_live=metrics_live[1],failure_blocks=metrics_blocks[1];
    metrics_failures(); CHECK(metrics_live[1]==failure_live && metrics_blocks[1]==failure_blocks);
    CHECK(metrics_stops>=6 && metrics_stop_max>0);
    printf("checkpoint_cancel_stops=%zu max_observed_token_to_return_ms=%.6f native_live_after_failures=%zu\n",metrics_stops,metrics_stop_max*1000,metrics_live[0]);
    printf("work_bounds handshake_bytes=%u peer_certificates=16 certificate_bytes=%u rsa_bits=4096 record_bytes=%u plaintext_bytes=%u; one_step_may_verify_complete_chain; elapsed_not_hard_realtime_SLA\n",TN_HANDSHAKE_MAX,TN_CERT_MAX,TN_RECORD,TN_PLAIN);
    puts("TLS METRICS PASS"); return 0;
}
