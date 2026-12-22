#include <stdio.h>
#include <time.h>
#include <stdatomic.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#endif
#define CHECK(x) do { if(!(x)) { fprintf(stderr,"FAIL %d: %s (provider=%lld)\n",__LINE__,#x,(long long)tn_tls_last_code()); abort(); } } while(0)
static atomic_ulong gc_brackets;
static TN_THREAD_LOCAL tn_context *fake_budget_context;
static TN_THREAD_LOCAL int fake_cancel_message,fake_deadline_message;
static TN_THREAD_LOCAL unsigned fake_cancel_checks,fake_time_checks;
int64_t tn_cancel_is_set(int64_t token) {
    fake_cancel_checks++;
    return token==9001 && fake_budget_context && fake_budget_context->budget_last_message==fake_cancel_message;
}
int64_t tn_clock_monotonic_ns(void) {
    fake_time_checks++;
    return fake_budget_context && fake_budget_context->budget_last_message==fake_deadline_message ? 100 : 0;
}
void tn_gc_blocking_call(void (*fn)(void *),void *arg) { atomic_fetch_add(&gc_brackets,1); fn(arg); }
#define BYTES(p) (uintptr_t)(p),sizeof(p)-1
#define T2025 INT64_C(1735689600)
#define T2035 INT64_C(2051222400)
#define T2010 INT64_C(1262304000)
#define T2050 INT64_C(2524608000)
typedef struct tls_pair { int64_t client,server; int cr,sr; unsigned checkpoints; } tls_pair;
static void destroy(tls_pair *p) { tn_tls_release(p->client); tn_tls_release(p->server); p->client=p->server=0; }
static tls_pair pair_new(int clock_chain,int large,int cn,int64_t when) {
    const unsigned char *root=clock_chain ? clock_ca_pem : engine_ca_pem;
    size_t root_len=clock_chain ? sizeof clock_ca_pem-1 : sizeof engine_ca_pem-1;
    const unsigned char *leaf=clock_chain ? clock_chain_pem : large ? engine_big_pem : cn ? engine_cn_pem : engine_leaf_pem;
    size_t leaf_len=clock_chain ? sizeof clock_chain_pem-1 : large ? sizeof engine_big_pem-1 : cn ? sizeof engine_cn_pem-1 : sizeof engine_leaf_pem-1;
    const unsigned char *key=clock_chain ? clock_key_pem : engine_key_pem;
    size_t key_len=clock_chain ? sizeof clock_key_pem-1 : sizeof engine_key_pem-1;
    int64_t roots=tn_tls_trust_new(1,(uintptr_t)root,root_len);
    int64_t identity=tn_tls_identity_new(1,(uintptr_t)leaf,leaf_len,(uintptr_t)key,key_len);
    CHECK(roots>0 && identity>0);
    unsigned char alpn[]={2,'t','n',3,0xff,0xfe,0xfd};
    int64_t cc=tn_tls_client_config(roots,(uintptr_t)"LOCALHOST",9,when,(uintptr_t)alpn,sizeof alpn);
    int64_t sc=tn_tls_server_config(identity,when==T2025 ? T2035 : T2025,(uintptr_t)alpn,sizeof alpn);
    CHECK(cc>0 && sc>0);
    tls_pair p={tn_tls_context_new(cc),tn_tls_context_new(sc),3,3,0};
    CHECK(p.client>0 && p.server>0);
    tn_tls_release(roots); tn_tls_release(identity); tn_tls_release(cc); tn_tls_release(sc);
    return p;
}
static void move_wire(int64_t from,int64_t to,int chunk,int tamper) {
    unsigned char buffer[16384];
    int64_t available=tn_tls_output_count(from); if(available<0) return;
    if(tamper && available) { tn_context *sender=tn_ctx(from); sender->output[sender->out_end-1]^=1; }
    while(available) {
        size_t room=TN_INPUT-tn_ctx(to)->in_end; if(!room) return;
        size_t n=available>(int64_t)sizeof buffer ? sizeof buffer : (size_t)available;
        if(chunk && n>(size_t)chunk) n=(size_t)chunk;
        if(n>room) n=room;
        int64_t read=tn_tls_output_copy(from,(uintptr_t)buffer,n); CHECK(read==(int64_t)n);
        CHECK(tn_tls_feed(to,(uintptr_t)buffer,n)==(int64_t)n);
        available-=read;
    }
}
static void handshake(tls_pair *p,int chunk) {
    for(unsigned i=0;i<100000;i++) {
        if(p->cr && p->cr>=0) p->cr=(int)tn_tls_handshake(p->client);
        if(p->cr==3) p->checkpoints++;
        if(p->cr<0) return;
        move_wire(p->client,p->server,chunk,0);
        if(p->sr && p->sr>=0) p->sr=(int)tn_tls_handshake(p->server);
        if(p->sr==3) p->checkpoints++;
        if(p->sr<0) return;
        move_wire(p->server,p->client,chunk,0);
        if(!p->cr && !p->sr) return;
    }
    CHECK(0);
}
static void exchange(tls_pair *p,int tamper) {
    const unsigned char message[]="authenticated plaintext, never ciphertext counts";
    int write=3,read=3;
    for(unsigned i=0;i<10000 && (write || read);i++) {
        if(write>0) write=(int)tn_tls_write(p->client,(uintptr_t)message,sizeof message-1);
        CHECK(write>=0);
        move_wire(p->client,p->server,1,tamper); tamper=0;
        if(read>0) read=(int)tn_tls_read(p->server,1024);
        move_wire(p->server,p->client,1,0);
        if(read<0) { CHECK(read==-12); CHECK(tn_tls_read(p->server,0)==-2); CHECK(tn_tls_write(p->server,0,0)==-2); return; }
    }
    CHECK(write==0 && read==0);
    CHECK(tn_tls_result_count(p->client)==sizeof message-1);
    CHECK(tn_tls_result_count(p->server)==sizeof message-1);
    unsigned char plain[1024];
    CHECK(tn_tls_read_copy(p->server,(uintptr_t)plain,sizeof plain)==sizeof message-1);
    CHECK(!memcmp(plain,message,sizeof message-1));
}
static void buffered_tls_input(void) {
    tls_pair p = pair_new(0, 0, 0, T2025);
    handshake(&p, 0);
    CHECK(p.cr == 0 && p.sr == 0);
    const unsigned char message[] = "abc";
    int write = 3;
    for (unsigned i = 0; i < 100 && write; ++i) {
        write = (int)tn_tls_write(p.client, BYTES(message));
        CHECK(write >= 0);
        move_wire(p.client, p.server, 0, 0);
    }
    CHECK(write == 0);
    CHECK(!tn_tls_input_idle(p.server));
    unsigned char byte;
    for (size_t i = 0; i < sizeof(message) - 1; ++i) {
        CHECK(tn_tls_read(p.server, 1) == 0);
        CHECK(tn_tls_read_copy(p.server, (uintptr_t)&byte, 1) == 1 && byte == message[i]);
        CHECK(tn_tls_input_idle(p.server) == (i == sizeof(message) - 2));
    }
    destroy(&p);
}

static void close_half(tls_pair *p) {
    int close=3,read=3;
    for(unsigned i=0;i<10000 && (close || read);i++) {
        if(close>0) close=(int)tn_tls_shutdown(p->client);
        CHECK(close>=0); move_wire(p->client,p->server,1,0);
        if(read>0) read=(int)tn_tls_read(p->server,32);
        CHECK(read>=0);
    }
    CHECK(close==0 && read==0 && tn_tls_result_count(p->server)==0);
}
static void orderly_close(tls_pair *p) {
    close_half(p);
    CHECK(tn_tls_write(p->client,0,0)==-2);
    CHECK(tn_tls_shutdown(p->client)==0);
    tn_tls_poison(p->client); CHECK(tn_tls_shutdown(p->client)==-2);
}
static int chosen;
static int nested_active;
static void observe(tn_context *c,X509_STORE_CTX *store) {
    if(X509_STORE_CTX_get_error_depth(store)==1) chosen=(int)ASN1_INTEGER_get(X509_get_serialNumber(X509_STORE_CTX_get_current_cert(store)));
    if(!nested_active && X509_STORE_CTX_get_error_depth(store)==0) {
        nested_active=1;
        X509_STORE_CTX *inner=X509_STORE_CTX_new(); X509_STORE *roots=X509_STORE_new();
        CHECK(inner && roots);
        for(int i=0;i<sk_X509_num(c->config->material->chain);i++) CHECK(X509_STORE_add_cert(roots,sk_X509_value(c->config->material->chain,i)));
        CHECK(X509_STORE_CTX_init(inner,roots,X509_STORE_CTX_get0_cert(store),X509_STORE_CTX_get0_untrusted(store)));
        X509_VERIFY_PARAM_set_time(X509_STORE_CTX_get0_param(inner),(time_t)T2050);
        CHECK(X509_verify_cert(inner)==0 && X509_STORE_CTX_get_error(inner)==X509_V_ERR_CERT_HAS_EXPIRED);
        CHECK(X509_VERIFY_PARAM_get_time(X509_STORE_CTX_get0_param(store))==(time_t)c->config->seconds);
        X509_STORE_CTX_free(inner); X509_STORE_free(roots);
        nested_active=0;
    }
}
static void successful_case(int clock_chain,int large,int64_t when,int nested) {
    tls_pair p=pair_new(clock_chain,large,0,when);
    if(nested) tn_verify_observer=observe;
    handshake(&p,large ? 16384 : 1);
    CHECK(p.cr==0 && p.sr==0 && p.checkpoints);
    CHECK(SSL_version(tn_ctx(p.client)->ssl)==TLS1_3_VERSION);
    CHECK(!strcmp(SSL_get_cipher_name(tn_ctx(p.client)->ssl),"TLS_AES_128_GCM_SHA256"));
    CHECK(tn_tls_alpn_count(p.client)==2 && tn_tls_alpn_count(p.server)==2);
    if(clock_chain) {
        STACK_OF(X509) *path=SSL_get0_verified_chain(tn_ctx(p.client)->ssl);
        CHECK(path && sk_X509_num(path)>=3);
        long serial=ASN1_INTEGER_get(X509_get_serialNumber(sk_X509_value(path,1)));
        CHECK(serial==(when==T2025 ? 11 : 12));
        if(nested) CHECK(chosen==serial);
        printf("verified_time=%lld selected_intermediate=%ld nested=%d\n",(long long)when,serial,nested);
    }
    if(large) {
        int bytes=i2d_X509(SSL_get0_peer_certificate(tn_ctx(p.client)->ssl),NULL);
        CHECK(bytes>65536); printf("verified_large_certificate_der_bytes=%d\n",bytes);
    }
    if(nested) tn_verify_observer=NULL;
    exchange(&p,0);
    tls_pair reverse={p.server,p.client,0,0,0}; exchange(&reverse,0);
    CHECK(SSL_key_update(tn_ctx(p.client)->ssl,SSL_KEY_UPDATE_NOT_REQUESTED)==1);
    exchange(&p,0); orderly_close(&p); destroy(&p);
}
static void early_close(void) {
    tls_pair p=pair_new(0,0,0,T2025);
    CHECK(tn_tls_handshake(p.client)>0);
    move_wire(p.client,p.server,16384,0);
    unsigned char alert[]={21,3,3,0,2,1,0};
    CHECK(tn_tls_feed(p.client,(uintptr_t)alert,sizeof alert)==sizeof alert);
    int r=3;
    for(int i=0;i<100 && r>0;i++) r=(int)tn_tls_handshake(p.client);
    CHECK(r<0 && !tn_ctx(p.client)->established);
    CHECK(tn_tls_handshake(p.client)==-2);
    destroy(&p);
}
static void raw_eof(void) {
    tls_pair p=pair_new(0,0,0,T2025); handshake(&p,17); CHECK(!p.cr && !p.sr);
    tn_tls_eof(p.server);
    int r=3; for(int i=0;i<100 && r>0;i++) r=(int)tn_tls_read(p.server,64);
    CHECK(r==-13); CHECK(tn_tls_read(p.server,0)==-2); CHECK(tn_tls_shutdown(p.server)==-2); destroy(&p);
}
/* Turn the real server's handshake flight into ONE valid TLS1.3 record.
 * Transcript bytes are unchanged. All four messages are already buffered inside
 * SSL when callbacks execute; cancellation must not depend on a Transport read. */
static size_t coalesced_flight(tls_pair *pair,unsigned char out[TN_RECORD]) {
    CHECK(tn_tls_handshake(pair->client)>0);
    move_wire(pair->client,pair->server,16384,0);
    CHECK(tn_tls_handshake(pair->server)>0);
    unsigned char aggregate[TN_PLAIN],key[16],iv[12]; size_t total=0; uint64_t sequence=0;
    while(tn_tls_output_count(pair->server)>0) {
        unsigned char record[TN_RECORD];
        CHECK(tn_tls_output_copy(pair->server,(uintptr_t)record,5)==5);
        size_t payload=((size_t)record[3]<<8)|record[4]; CHECK(payload<=TN_RECORD-5);
        CHECK(tn_tls_output_copy(pair->server,(uintptr_t)(record+5),payload)==(int64_t)payload);
        if(record[0]!=SSL3_RT_APPLICATION_DATA) {
            CHECK(tn_tls_feed(pair->client,(uintptr_t)record,payload+5)==(int64_t)(payload+5));
            CHECK(tn_tls_handshake(pair->client)>0);
            move_wire(pair->client,pair->server,16384,0);
            continue;
        }
        tn_context *client=tn_ctx(pair->client); CHECK(client->hs_key);
        CHECK(tn_expand(client->hs_secret,"key",key,sizeof key));
        CHECK(tn_expand(client->hs_secret,"iv",iv,sizeof iv));
        unsigned char nonce[12],plain[TN_RECORD]; memcpy(nonce,iv,sizeof nonce);
        for(unsigned i=0;i<8;i++) nonce[11-i]^=(unsigned char)(sequence>>(8*i));
        sequence++;
        EVP_CIPHER_CTX *aead=EVP_CIPHER_CTX_new(); int made=0,tail=0; CHECK(aead);
        CHECK(EVP_DecryptInit_ex(aead,EVP_aes_128_gcm(),NULL,key,nonce)>0);
        CHECK(EVP_DecryptUpdate(aead,NULL,&made,record,5)>0);
        CHECK(EVP_DecryptUpdate(aead,plain,&made,record+5,(int)payload-16)>0);
        CHECK(EVP_CIPHER_CTX_ctrl(aead,EVP_CTRL_AEAD_SET_TAG,16,record+5+payload-16)>0);
        CHECK(EVP_DecryptFinal_ex(aead,plain+made,&tail)>0); EVP_CIPHER_CTX_free(aead);
        size_t n=(size_t)(made+tail); while(n && !plain[n-1]) n--;
        CHECK(n && plain[n-1]==SSL3_RT_HANDSHAKE); n--;
        CHECK(n<=sizeof aggregate-total); memcpy(aggregate+total,plain,n); total+=n;
        tn_wipe(plain,sizeof plain); tn_wipe(nonce,sizeof nonce);
    }
    unsigned types[8],messages=0;
    for(size_t at=0;at<total;) {
        CHECK(total-at>=4 && messages<8); types[messages++]=aggregate[at];
        size_t n=tn_u24(aggregate+at+1); CHECK(n<=total-at-4); at+=n+4;
    }
    CHECK(messages==4 && types[0]==SSL3_MT_ENCRYPTED_EXTENSIONS && types[1]==SSL3_MT_CERTIFICATE &&
          types[2]==SSL3_MT_CERTIFICATE_VERIFY && types[3]==SSL3_MT_FINISHED);
    aggregate[total++]=SSL3_RT_HANDSHAKE;
    size_t encrypted=total+16; CHECK(encrypted+5<=TN_RECORD);
    out[0]=SSL3_RT_APPLICATION_DATA; out[1]=3; out[2]=3;
    out[3]=(unsigned char)(encrypted>>8); out[4]=(unsigned char)encrypted;
    EVP_CIPHER_CTX *aead=EVP_CIPHER_CTX_new(); int made=0,tail=0; CHECK(aead);
    CHECK(EVP_EncryptInit_ex(aead,EVP_aes_128_gcm(),NULL,key,iv)>0);
    CHECK(EVP_EncryptUpdate(aead,NULL,&made,out,5)>0);
    CHECK(EVP_EncryptUpdate(aead,out+5,&made,aggregate,(int)total)>0);
    CHECK(EVP_EncryptFinal_ex(aead,out+5+made,&tail)>0);
    CHECK(EVP_CIPHER_CTX_ctrl(aead,EVP_CTRL_AEAD_GET_TAG,16,out+5+made+tail)>0);
    EVP_CIPHER_CTX_free(aead); tn_wipe(aggregate,sizeof aggregate); tn_wipe(key,sizeof key); tn_wipe(iv,sizeof iv);
    return encrypted+5;
}
static void buffered_budget_case(int message,int deadline) {
    tls_pair p=pair_new(0,0,0,T2025); unsigned char flight[TN_RECORD];
    size_t n=coalesced_flight(&p,flight);
    tn_context *c=tn_ctx(p.client); fake_budget_context=c;
    fake_cancel_message=deadline ? -1 : message; fake_deadline_message=deadline ? message : -1;
    fake_cancel_checks=fake_time_checks=0;
    CHECK(tn_tls_feed(p.client,(uintptr_t)flight,n)==(int64_t)n);
    CHECK(tn_tls_set_budget(p.client,deadline ? 0 : 9001,deadline ? 100 : -1)==0);
    int r=(int)tn_tls_handshake(p.client);
    CHECK(r==(deadline ? -3 : -4));
    CHECK(c->budget_message_checks>=2 && c->budget_checks>=2);
    CHECK(c->budget_active==0 && c->budget_token==0);
    CHECK(!c->established && c->poisoned);
    if(message==SSL3_MT_CERTIFICATE) CHECK(c->budget_verify_runs==0);
    if(message==SSL3_MT_CERTIFICATE_VERIFY) CHECK(c->budget_verify_runs==1 && c->budget_security_denials>0);
    printf("buffered_coalesced_stop=%d message=%d checks=%zu message_callbacks=%zu x509_runs=%zu security_denials=%zu cancel_checks=%u time_checks=%u\n",
        r,message,c->budget_checks,c->budget_message_checks,c->budget_verify_runs,c->budget_security_denials,fake_cancel_checks,fake_time_checks);
    fake_budget_context=NULL; fake_cancel_message=fake_deadline_message=-1;
    tn_budget_clear(c); destroy(&p);
}
/* Supported provider fault controls, confined to this test executable. */
static void failing_private_rng(void) {
    EVP_RAND *algorithm=EVP_RAND_fetch(NULL,"TEST-RAND",NULL); CHECK(algorithm);
    EVP_RAND_CTX *empty=EVP_RAND_CTX_new(algorithm,NULL); CHECK(empty);
    unsigned strength=256;
    OSSL_PARAM parameters[]={OSSL_PARAM_construct_uint(OSSL_RAND_PARAM_STRENGTH,&strength),OSSL_PARAM_construct_end()};
    CHECK(EVP_RAND_instantiate(empty,strength,0,NULL,0,parameters));
    CHECK(RAND_set0_private(NULL,empty)); EVP_RAND_free(algorithm);
}
static void provider_rng_failure(void) {
    int64_t identity=tn_tls_identity_new(1,BYTES(fault_rsa_pem),BYTES(fault_rsa_key)); CHECK(identity>0);
    tn_tls_release(identity);
    failing_private_rng();
    identity=tn_tls_identity_new(1,BYTES(fault_rsa_pem),BYTES(fault_rsa_key));
    CHECK(identity==-7);
    CHECK(ERR_GET_LIB((unsigned long)(uint32_t)tn_tls_last_code())==ERR_LIB_EVP);
    CHECK(ERR_GET_REASON((unsigned long)(uint32_t)tn_tls_last_code())==EVP_R_GENERATE_ERROR);
    CHECK(RAND_set0_private(NULL,NULL));
    identity=tn_tls_identity_new(1,BYTES(fault_rsa_pem),BYTES(fault_rsa_key)); CHECK(identity>0); tn_tls_release(identity);
    tls_pair pair=pair_new(0,0,0,T2025);
    failing_private_rng();
    CHECK(tn_tls_handshake(pair.client)==-14 && tn_ctx(pair.client)->poisoned);
    CHECK(ERR_GET_REASON((unsigned long)(uint32_t)tn_tls_last_code())==EVP_R_GENERATE_ERROR);
    CHECK(RAND_set0_private(NULL,NULL)); destroy(&pair);
    puts("PROVIDER RNG FAULT PASS: valid RSA constructor EntropyUnavailable; SSL key generation EntropyUnavailable; first RNG code preserved");
}
typedef union provider_allocation { max_align_t alignment; size_t size; } provider_allocation;
static size_t provider_live;
static long provider_fail_after=-1;
static unsigned provider_faults;
static int provider_should_fail(void) {
    if(provider_fail_after<0) return 0;
    if(provider_fail_after--==0) { provider_fail_after=-1; provider_faults++; return 1; }
    return 0;
}
static void *provider_test_malloc(size_t n,const char *file,int line) {
    (void)file; (void)line;
    if(provider_should_fail() || n>SIZE_MAX-sizeof(provider_allocation)) return NULL;
    provider_allocation *p=malloc(sizeof *p+n); if(!p) return NULL;
    p->size=n; provider_live++; return p+1;
}
static void provider_test_free(void *bytes,const char *file,int line) {
    (void)file; (void)line;
    if(bytes) { provider_live--; free((provider_allocation *)bytes-1); }
}
static void *provider_test_realloc(void *bytes,size_t n,const char *file,int line) {
    if(!bytes) return provider_test_malloc(n,file,line);
    if(!n) { provider_test_free(bytes,file,line); return NULL; }
    if(provider_should_fail() || n>SIZE_MAX-sizeof(provider_allocation)) return NULL;
    provider_allocation *p=realloc((provider_allocation *)bytes-1,sizeof *p+n);
    if(!p) return NULL; p->size=n; return p+1;
}
static void provider_allocation_failure(void) {
    CHECK(CRYPTO_set_mem_functions(provider_test_malloc,provider_test_realloc,provider_test_free));
    int64_t roots=tn_tls_trust_new(1,BYTES(engine_ca_pem)); CHECK(roots>0); tn_tls_release(roots);
    int64_t identity=tn_tls_identity_new(1,BYTES(fault_rsa_pem),BYTES(fault_rsa_key)); CHECK(identity>0); tn_tls_release(identity);
    ERR_raise(ERR_LIB_ASN1,ERR_R_MALLOC_FAILURE); ERR_clear_error(); /* warm the error queue too */
    size_t baseline=provider_live; unsigned failures=0;
    for(long index=0;index<16;index++) {
        provider_fail_after=index; unsigned before=provider_faults;
        roots=tn_tls_trust_new(1,BYTES(engine_ca_pem));
        provider_fail_after=-1; CHECK(provider_faults==before+1);
        CHECK(roots>0 || roots==-6);
        if(roots>0) tn_tls_release(roots); else { failures++; CHECK(tn_tls_last_code()!=0); }
        ERR_clear_error(); CHECK(provider_live==baseline);
    }
    CHECK(failures>0);
    printf("PROVIDER ALLOCATION FAULT PASS: faults=%u typed_resource_failures=%u provider_live_baseline=%zu; no retained parse allocations\n",provider_faults,failures,baseline);
}
static void provider_error_stack(void) {
    ERR_clear_error();
    ERR_raise(ERR_LIB_ASN1,ERR_R_MALLOC_FAILURE);
    unsigned long first=ERR_peek_error();
    ERR_raise(ERR_LIB_ASN1,ERR_R_ASN1_LIB); /* outer parser wrapper */
    CHECK(tn_provider_failure(-2,-6,-7)==-6);
    CHECK(tn_tls_last_code()==(int64_t)(int32_t)first && ERR_peek_error()==0);
    ERR_raise(ERR_LIB_RAND,RAND_R_ERROR_RETRIEVING_ENTROPY); first=ERR_peek_error();
    ERR_raise(ERR_LIB_EVP,ERR_R_BN_LIB); /* RSA/pairwise wrapper must not hide RNG failure */
    CHECK(tn_provider_failure(-3,-6,-7)==-7);
    CHECK(tn_tls_last_code()==(int64_t)(int32_t)first);
    ERR_raise(ERR_LIB_PROV,PROV_R_ERROR_RETRIEVING_ENTROPY); first=ERR_peek_error();
    ERR_raise(ERR_LIB_SSL,ERR_R_INTERNAL_ERROR);
    CHECK(tn_provider_failure(-12,-15,-14)==-14);
    CHECK(tn_tls_last_code()==(int64_t)(int32_t)first);
    ERR_raise(ERR_LIB_PROV,ERR_R_MALLOC_FAILURE); first=ERR_peek_error();
    ERR_raise(ERR_LIB_SSL,SSL_R_CERTIFICATE_VERIFY_FAILED);
    CHECK(tn_provider_failure(-5,-15,-14)==-15);
    CHECK(tn_tls_last_code()==(int64_t)(int32_t)first);
    ERR_raise(ERR_LIB_ASN1,ERR_R_ASN1_LIB); first=ERR_peek_error();
    CHECK(tn_provider_failure(-3,-6,-7)==-3); /* malformed fallback is unchanged */
    CHECK(tn_tls_last_code()==(int64_t)(int32_t)first);
    ERR_raise(ERR_LIB_RAND,RAND_R_REQUEST_TOO_LARGE_FOR_DRBG);
    CHECK(tn_provider_failure(-17,-15,-14)==-17); /* not an entropy-source failure */
    CHECK(tn_provider_failure(-8,-6,-7)==-8 && tn_tls_last_code()==0);
    puts("PROVIDER ERR STACK PASS: wrapped OOM/entropy classified; first code preserved; malformed fallback retained");
}
static void alpn_alert(void) {
    tls_pair p=pair_new(0,0,0,T2025);
    tn_context *old=tn_ctx(p.server);
    unsigned char other[]={5,'o','t','h','e','r'};
    int64_t config=tn_tls_server_config(tn_handle(old->config->material),T2025,(uintptr_t)other,sizeof other);
    CHECK(config>0);
    int64_t replacement=tn_tls_context_new(config); CHECK(replacement>0);
    tn_tls_release(config); tn_tls_release(p.server); p.server=replacement;
    handshake(&p,16384); CHECK(p.sr==-11);
    CHECK(tn_tls_output_count(p.server)>0);
    move_wire(p.server,p.client,16384,0);
    int r=3; for(int i=0;i<100 && r>0;i++) r=(int)tn_tls_handshake(p.client);
    CHECK(r==-11); destroy(&p);
    puts("ALPN fatal alert reaches peer as NoApplicationProtocol");
}
static void coalesced_budget(void) {
    /* First prove the transformed, already-buffered flight is a valid handshake. */
    tls_pair p=pair_new(0,0,0,T2025); unsigned char flight[TN_RECORD];
    size_t n=coalesced_flight(&p,flight);
    CHECK(tn_tls_feed(p.client,(uintptr_t)flight,n)==(int64_t)n);
    CHECK(tn_tls_set_budget(p.client,0,-1)==0); /* default security policy still accepts valid TLS */
    handshake(&p,16384); CHECK(!p.cr && !p.sr);
    CHECK(!tn_ctx(p.client)->budget_active);
    exchange(&p,0); destroy(&p);
    buffered_budget_case(SSL3_MT_CERTIFICATE,0);
    buffered_budget_case(SSL3_MT_CERTIFICATE,1);
    buffered_budget_case(SSL3_MT_CERTIFICATE_VERIFY,0);
    p=pair_new(0,0,0,T2025);
    tn_context *c=tn_ctx(p.client); fake_budget_context=c;
    fake_cancel_message=c->budget_last_message; fake_deadline_message=c->budget_last_message;
    CHECK(tn_tls_set_budget(p.client,9001,0)==0);
    CHECK(tn_tls_handshake(p.client)==-4); /* preset cancellation precedes deadline */
    CHECK(c->budget_active==0 && c->budget_token==0);
    fake_budget_context=NULL; fake_cancel_message=fake_deadline_message=-1; destroy(&p);
    p=pair_new(0,0,0,T2025); c=tn_ctx(p.client);
    CHECK(tn_tls_set_budget(p.client,-1,-1)==-1 && !c->budget_active);
    CHECK(tn_tls_set_budget(p.client,0,-2)==-1 && !c->budget_active);
    CHECK(tn_tls_set_budget(p.client,0,-1)==0);
    CHECK(tn_tls_write(p.client,0,0)==-2); /* validation return must end borrowed scope */
    CHECK(!c->budget_active && !c->budget_token);
    tn_budget_clear(c); destroy(&p);
}
#ifdef _WIN32
static DWORD WINAPI concurrent_worker(void *arg) { successful_case(1,0,(int64_t)(intptr_t)arg,0); OPENSSL_thread_stop(); return 0; }
#else
static void *concurrent_worker(void *arg) { successful_case(1,0,(int64_t)(intptr_t)arg,0); OPENSSL_thread_stop(); return NULL; }
#endif
static void mutual_and_resume(void) {
    int64_t roots=tn_tls_trust_new(1,BYTES(engine_ca_pem));
    int64_t identity=tn_tls_identity_new(1,BYTES(engine_leaf_pem),BYTES(engine_key_pem));
    int64_t client=tn_tls_identity_new(1,BYTES(engine_client_pem),BYTES(engine_key_pem));
    CHECK(roots>0 && identity>0 && client>0);
    int64_t cc=tn_tls_client_config_options(roots,BYTES("localhost"),T2025,0,0,client,1);
    int64_t sc=tn_tls_server_config_options(identity,T2025,0,0,roots,1);
    int64_t other=tn_tls_server_config_options(identity,T2025,0,0,roots,1);
    int64_t expired=tn_tls_server_config_options(identity,T2050,0,0,roots,0);
    int64_t plain=tn_tls_client_config(roots,BYTES("localhost"),T2025,0,0);
    int64_t wrong=tn_tls_client_config_options(roots,BYTES("localhost"),T2025,0,0,identity,0);
    CHECK(cc>0 && sc>0 && other>0 && expired>0 && plain>0 && wrong>0);

    tls_pair p={tn_tls_context_new(plain),tn_tls_context_new(sc),3,3,0};
    handshake(&p,17); CHECK(p.sr==-5); destroy(&p);
    p=(tls_pair){tn_tls_context_new(wrong),tn_tls_context_new(sc),3,3,0};
    handshake(&p,17); CHECK(p.sr==-5); destroy(&p);
    p=(tls_pair){tn_tls_context_new(cc),tn_tls_context_new(expired),3,3,0};
    handshake(&p,17); CHECK(p.sr==-8); destroy(&p);
    for(int i=0;i<3;i++) {
        p=(tls_pair){tn_tls_context_new(cc),tn_tls_context_new(i==2 ? other : sc),3,3,0};
        handshake(&p,17); CHECK(!p.cr && !p.sr);
        CHECK(tn_tls_session_reused(p.client)==(i==1));
        CHECK(tn_tls_session_reused(p.server)==(i==1));
        exchange(&p,0);
        tls_pair reverse={p.server,p.client,0,0,0};
        exchange(&reverse,0); /* Consume the post-handshake ticket. */
        close_half(&p);
        close_half(&reverse);
        destroy(&p);
    }
    tn_tls_release(plain); tn_tls_release(wrong); tn_tls_release(other); tn_tls_release(expired);
    tn_tls_release(cc); tn_tls_release(sc);
    tn_tls_release(roots); tn_tls_release(identity); tn_tls_release(client);
}

static void sni_peer(tls_pair *pair,long serial,int resumed) {
    CHECK(pair->client>0 && pair->server>0);
    handshake(pair,17); CHECK(!pair->cr && !pair->sr);
    CHECK(tn_tls_session_reused(pair->client)==resumed && tn_tls_session_reused(pair->server)==resumed);
    X509 *peer=SSL_get0_peer_certificate(tn_ctx(pair->client)->ssl);
    CHECK(peer && ASN1_INTEGER_get(X509_get_serialNumber(peer))==serial);
}

static void sni_keep_ticket(tls_pair *pair) {
    tls_pair reverse={pair->server,pair->client,0,0,0};
    exchange(&reverse,0);
    close_half(pair);
    close_half(&reverse);
    destroy(pair);
}

typedef struct sni_publish_test {
    int64_t slot,client;
    atomic_int ready,changed;
} sni_publish_test;

static void sni_thread_yield(void) {
#ifdef _WIN32
    Sleep(1);
#else
    sched_yield();
#endif
}

#ifdef _WIN32
static DWORD WINAPI concurrent_sni_snapshot(void *arg) {
#else
static void *concurrent_sni_snapshot(void *arg) {
#endif
    sni_publish_test *test=arg;
    int64_t old=tn_tls_server_slot_snapshot(test->slot);
    CHECK(old>0);
    atomic_store(&test->ready,1);
    while(!atomic_load(&test->changed)) sni_thread_yield();
    tls_pair pair={tn_tls_context_new(test->client),tn_tls_context_new(old),3,3,0};
    sni_peer(&pair,32,0); destroy(&pair);
    tn_tls_release(old);
    int64_t fresh=tn_tls_server_slot_snapshot(test->slot);
    CHECK(fresh>0);
    pair=(tls_pair){tn_tls_context_new(test->client),tn_tls_context_new(fresh),3,3,0};
    sni_peer(&pair,39,0); destroy(&pair);
    tn_tls_release(fresh);
    OPENSSL_thread_stop();
    return 0;
}

static void routed_server_and_rotation(void) {
    const int64_t roots=tn_tls_trust_new(1,BYTES(engine_ca_pem));
    const int64_t fallback=tn_tls_identity_new(1,BYTES(engine_ip_pem),BYTES(engine_key_pem));
    const int64_t primary=tn_tls_identity_new(1,BYTES(engine_leaf_pem),BYTES(engine_key_pem));
    const int64_t alt=tn_tls_identity_new(1,BYTES(engine_route_pem),BYTES(fault_rsa_key));
    const int64_t rotated=tn_tls_identity_new(1,BYTES(engine_rotated_pem),BYTES(engine_rotated_key_pem));
    const int64_t client_cert=tn_tls_identity_new(1,BYTES(engine_client_pem),BYTES(engine_key_pem));
    CHECK(roots>0 && fallback>0 && primary>0 && alt>0 && rotated>0 && client_cert>0);

    uintptr_t routes[]={(uintptr_t)"LOCALHOST",9,(uintptr_t)primary,0,
                        (uintptr_t)"alt.test",8,(uintptr_t)alt,(uintptr_t)roots};
    int64_t initial=tn_tls_server_config_routed(fallback,T2025,0,0,0,1,(uintptr_t)routes,2);
    CHECK(initial>0);
    routes[2]=(uintptr_t)rotated;
    int64_t next=tn_tls_server_config_routed(fallback,T2025,0,0,0,1,(uintptr_t)routes,2);
    CHECK(next>0);
    routes[4]=(uintptr_t)"localhost"; routes[5]=9;
    CHECK(tn_tls_server_config_routed(fallback,T2025,0,0,0,1,(uintptr_t)routes,2)==-1); /* SAN mismatch */
    routes[6]=(uintptr_t)rotated;
    CHECK(tn_tls_server_config_routed(fallback,T2025,0,0,0,1,(uintptr_t)routes,2)==-1); /* normalized duplicate */
    CHECK(tn_tls_server_config_routed(fallback,T2025,0,0,0,1,(uintptr_t)routes,65)==-1);

    int64_t slot=tn_tls_server_slot_new(initial);
    CHECK(slot>0);
    int64_t before=tn_tls_server_slot_snapshot(slot);
    int64_t anonymous=tn_tls_client_config_options(roots,BYTES("localhost"),T2025,0,0,0,1);
    int64_t plain=tn_tls_client_config(roots,BYTES("localhost"),T2025,0,0);
    int64_t mutual=tn_tls_client_config_options(roots,BYTES("alt.test"),T2025,0,0,client_cert,1);
    int64_t blocked=tn_tls_client_config(roots,BYTES("alt.test"),T2025,0,0);
    int64_t unknown=tn_tls_client_config(roots,BYTES("unknown.test"),T2025,0,0);
    const unsigned char address[]={127,0,0,1};
    int64_t ip=tn_tls_client_config_ip(roots,(uintptr_t)address,sizeof address,T2025,0,0,0,0);
    CHECK(before>0 && anonymous>0 && plain>0 && mutual>0 && blocked>0 && unknown>0 && ip>0);

    tls_pair pair={tn_tls_context_new(ip),tn_tls_context_new(before),3,3,0};
    sni_peer(&pair,36,0); destroy(&pair);
    pair=(tls_pair){tn_tls_context_new(unknown),tn_tls_context_new(before),3,3,0};
    handshake(&pair,17); CHECK(pair.sr==-10); destroy(&pair);
    pair=(tls_pair){tn_tls_context_new(mutual),tn_tls_context_new(before),3,3,0};
    sni_peer(&pair,38,0); sni_keep_ticket(&pair);
    pair=(tls_pair){tn_tls_context_new(blocked),tn_tls_context_new(before),3,3,0};
    CHECK(pair.client>0 && pair.server>0);
    CHECK(SSL_set1_sigalgs_list(tn_ctx(pair.client)->ssl,"ecdsa_secp256r1_sha256"));
    handshake(&pair,17);
    CHECK(pair.sr<0 && !SSL_get0_peer_certificate(tn_ctx(pair.client)->ssl));
    destroy(&pair);

    for(int i=0;i<2;i++) {
        pair=(tls_pair){tn_tls_context_new(anonymous),tn_tls_context_new(before),3,3,0};
        sni_peer(&pair,32,i); sni_keep_ticket(&pair);
    }
    SSL_SESSION *ticket=((tn_config *)tn_obj(anonymous))->session;
    CHECK(ticket);
    pair=(tls_pair){tn_tls_context_new(blocked),tn_tls_context_new(before),3,3,0};
    CHECK(pair.client>0 && pair.server>0 && SSL_set_session(tn_ctx(pair.client)->ssl,ticket));
    handshake(&pair,17); CHECK(pair.sr==-5); destroy(&pair); /* a ticket cannot cross into mTLS */

    CHECK(tn_tls_server_slot_replace(slot,anonymous)==-1);
    CHECK(tn_tls_server_slot_replace(slot,initial)==0);
    int64_t republished=tn_tls_server_slot_snapshot(slot);
    CHECK(republished>0 && republished!=before);
    pair=(tls_pair){tn_tls_context_new(anonymous),tn_tls_context_new(republished),3,3,0};
    sni_peer(&pair,32,0); sni_keep_ticket(&pair);
    tn_tls_release(republished);

    sni_publish_test test={.slot=slot,.client=plain};
#ifdef _WIN32
    HANDLE thread=CreateThread(NULL,0,concurrent_sni_snapshot,&test,0,NULL);
    CHECK(thread);
#else
    pthread_t thread; CHECK(!pthread_create(&thread,NULL,concurrent_sni_snapshot,&test));
#endif
    while(!atomic_load(&test.ready)) sni_thread_yield();
    CHECK(tn_tls_server_slot_replace(slot,next)==0);
    atomic_store(&test.changed,1);
#ifdef _WIN32
    CHECK(WaitForSingleObject(thread,60000)==WAIT_OBJECT_0);
    CloseHandle(thread);
#else
    CHECK(!pthread_join(thread,NULL));
#endif
    tn_tls_release(ip); tn_tls_release(unknown); tn_tls_release(blocked); tn_tls_release(mutual);
    tn_tls_release(plain); tn_tls_release(anonymous); tn_tls_release(before); tn_tls_release(slot);
    tn_tls_release(next); tn_tls_release(initial); tn_tls_release(client_cert); tn_tls_release(rotated);
    tn_tls_release(alt); tn_tls_release(primary); tn_tls_release(fallback); tn_tls_release(roots);
    puts("SNI PASS: exact routes, per-name mTLS, ticket isolation and concurrent rotation");
}

static int64_t test_required_crls(int64_t roots,const unsigned char *a,size_t an,
                                  const unsigned char *b,size_t bn) {
    unsigned char wire[2048];
    CHECK(an+bn+8<=sizeof wire);
    size_t used=0;
    const unsigned char *lists[]={a,b};
    const size_t lengths[]={an,bn};
    for(size_t i=0;i<2;i++) {
        const size_t size=lengths[i];
        if(!lists[i]) break;
        for(int j=3;j>=0;j--) wire[used++]=(unsigned char)(size>>(j*8));
        memcpy(wire+used,lists[i],size); used+=size;
    }
    return tn_tls_trust_require_crls(roots,(uintptr_t)wire,used);
}

static void expect_revocation_result(int64_t roots,int64_t server,int64_t at,int expected) {
    int64_t client=tn_tls_client_config(roots,BYTES("localhost"),at,0,0);
    CHECK(client>0);
    tls_pair pair={tn_tls_context_new(client),tn_tls_context_new(server),3,3,0};
    CHECK(pair.client>0 && pair.server>0);
    handshake(&pair,17);
    CHECK(pair.cr==expected);
    if(!expected) { CHECK(!pair.sr); exchange(&pair,0); }
    destroy(&pair);
    tn_tls_release(client);
}

#define CRL_DATA(name) (name),sizeof(name)
static void required_revocation(void) {
    int64_t base=tn_tls_trust_new(1,BYTES(engine_ca_pem));
    CHECK(base>0);
    int64_t good=test_required_crls(base,CRL_DATA(engine_crl_good_der),NULL,0);
    int64_t revoked=test_required_crls(good,CRL_DATA(engine_crl_revoked_der),NULL,0);
    int64_t invalid=test_required_crls(base,CRL_DATA(engine_crl_unauthenticated_der),NULL,0);
    int64_t absent=test_required_crls(base,CRL_DATA(engine_crl_other_der),NULL,0);
    int64_t complete=test_required_crls(base,CRL_DATA(engine_crl_good_der),CRL_DATA(engine_crl_branch_der));
    int64_t bad_intermediate=test_required_crls(base,CRL_DATA(engine_crl_revoke_intermediate_der),CRL_DATA(engine_crl_branch_der));
    CHECK(good>0 && revoked>0 && invalid>0 && absent>0 && complete>0 && bad_intermediate>0);
    CHECK(test_required_crls(base,CRL_DATA(engine_crl_good_der),CRL_DATA(engine_crl_revoked_der))==-2);
    CHECK(test_required_crls(base,engine_crl_good_der,sizeof engine_crl_good_der-1,NULL,0)==-2);

    int64_t leaf=tn_tls_identity_new(1,BYTES(engine_leaf_pem),BYTES(engine_key_pem));
    CHECK(leaf>0);
    int64_t server=tn_tls_server_config(leaf,T2025,0,0);
    CHECK(server>0);
    expect_revocation_result(good,server,T2025,0);
    expect_revocation_result(revoked,server,T2025,-18);
    expect_revocation_result(invalid,server,T2025,-19);
    expect_revocation_result(absent,server,T2025,-19);
    expect_revocation_result(good,server,T2035,-19);
    CHECK(tn_tls_client_config_options(good,BYTES("localhost"),T2025,0,0,0,1)==-1);
    CHECK(tn_tls_server_config_options(leaf,T2025,0,0,good,1)==-1);
    uintptr_t route[]={(uintptr_t)"localhost",9,(uintptr_t)leaf,(uintptr_t)good};
    CHECK(tn_tls_server_config_routed(leaf,T2025,0,0,0,1,(uintptr_t)route,1)==-1);

    unsigned char chain[sizeof engine_crl_leaf_pem+sizeof engine_crl_intermediate_pem-2];
    memcpy(chain,engine_crl_leaf_pem,sizeof engine_crl_leaf_pem-1);
    memcpy(chain+sizeof engine_crl_leaf_pem-1,engine_crl_intermediate_pem,sizeof engine_crl_intermediate_pem-1);
    int64_t branch_identity=tn_tls_identity_new(1,(uintptr_t)chain,sizeof chain,BYTES(engine_key_pem));
    CHECK(branch_identity>0);
    int64_t branch=tn_tls_server_config(branch_identity,T2025,0,0);
    CHECK(branch>0);
    expect_revocation_result(complete,branch,T2025,0);
    expect_revocation_result(good,branch,T2025,-19);
    expect_revocation_result(bad_intermediate,branch,T2025,-18);

    int64_t client_identity=tn_tls_identity_new(1,BYTES(engine_client_pem),BYTES(engine_key_pem));
    int64_t client=tn_tls_client_config_options(base,BYTES("localhost"),T2025,0,0,client_identity,0);
    int64_t mutual=tn_tls_server_config_options(leaf,T2025,0,0,revoked,0);
    CHECK(client_identity>0 && client>0 && mutual>0);
    tls_pair pair={tn_tls_context_new(client),tn_tls_context_new(mutual),3,3,0};
    CHECK(pair.client>0 && pair.server>0);
    handshake(&pair,17); CHECK(pair.sr==-18);
    destroy(&pair);

    tn_tls_release(base); /* Both trust variants own the same original anchors. */
    expect_revocation_result(good,server,T2025,0);
    tn_tls_release(mutual); tn_tls_release(client); tn_tls_release(client_identity);
    tn_tls_release(branch); tn_tls_release(branch_identity); tn_tls_release(server); tn_tls_release(leaf);
    tn_tls_release(bad_intermediate); tn_tls_release(complete); tn_tls_release(absent);
    tn_tls_release(invalid); tn_tls_release(revoked); tn_tls_release(good);
    puts("CRL PASS: revoked leaf, intermediate and client; required signed and current coverage");
}
#undef CRL_DATA

static void ip_identity(void) {
    static const unsigned char ips[][16]={
        {127,0,0,1},
        {0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1},
        {127,0,0,2},
        {0,0,0,0,0,0,0,0,0,0,255,255,127,0,0,1},
    };
    const size_t lengths[]={4,16,4,16};
    int64_t roots=tn_tls_trust_new(1,BYTES(engine_ca_pem));
    int64_t identity=tn_tls_identity_new(1,BYTES(engine_ip_pem),BYTES(engine_key_pem));
    CHECK(roots>0 && identity>0);
    int64_t server=tn_tls_server_config(identity,T2025,0,0);
    CHECK(server>0);
    CHECK(tn_tls_client_config_ip(roots,(uintptr_t)ips[0],3,T2025,0,0,0,0)==-1);
    CHECK(tn_tls_client_config_ip(roots,0,4,T2025,0,0,0,0)==-1);
    for(size_t i=0;i<sizeof lengths/sizeof *lengths;i++) {
        int64_t client=tn_tls_client_config_ip(roots,(uintptr_t)ips[i],lengths[i],T2025,0,0,0,0);
        CHECK(client>0);
        tls_pair p={tn_tls_context_new(client),tn_tls_context_new(server),3,3,0};
        CHECK(p.client>0 && p.server>0);
        handshake(&p,17);
        if(i<2) {
            CHECK(!p.cr && !p.sr);
            CHECK(!SSL_get_servername(tn_ctx(p.server)->ssl,TLSEXT_NAMETYPE_host_name));
            exchange(&p,0);
        } else CHECK(p.cr==-7);
        destroy(&p);
        tn_tls_release(client);
    }
    tn_tls_release(server); tn_tls_release(identity);
    identity=tn_tls_identity_new(1,BYTES(engine_ip_text_pem),BYTES(engine_key_pem));
    CHECK(identity>0);
    server=tn_tls_server_config(identity,T2025,0,0);
    int64_t client=tn_tls_client_config_ip(roots,(uintptr_t)ips[0],lengths[0],T2025,0,0,0,0);
    CHECK(client>0 && server>0);
    tls_pair text={tn_tls_context_new(client),tn_tls_context_new(server),3,3,0};
    CHECK(text.client>0 && text.server>0);
    handshake(&text,17); CHECK(text.cr==-7); destroy(&text);
    tn_tls_release(client); tn_tls_release(server); tn_tls_release(identity); tn_tls_release(roots);
    puts("IP SAN PASS: IPv4, IPv6, exact matching, no text fallback or SNI");
}

static void platform_trust_snapshots(void) {
    int64_t custom=tn_tls_trust_new(1,BYTES(engine_ca_pem));
    CHECK(custom>0);
    tn_material *injected=(tn_material *)tn_obj(custom);
    CHECK(sk_X509_num(injected->chain)==1 && !injected->disallowed);
    tn_material bundle={0};
    bundle.chain=sk_X509_new_null();
    CHECK(bundle.chain);
    static const unsigned char comments[]="# distribution metadata\n\n";
    CHECK(tn_roots_parse_bundle(&bundle,comments,sizeof comments-1)==0);
    CHECK(tn_roots_parse_bundle(&bundle,engine_ca_pem,sizeof engine_ca_pem-1)==0);
    CHECK(tn_roots_parse_bundle(&bundle,engine_ca_pem,sizeof engine_ca_pem-1)==0);
    CHECK(sk_X509_num(bundle.chain)==1);
    CHECK(tn_roots_parse_bundle(&bundle,(const unsigned char *)"not a certificate",17)==-2);
    X509 *anchor=X509_dup(sk_X509_value(bundle.chain,0));
    BIO *aux=BIO_new(BIO_s_mem());
    CHECK(anchor && aux);
    CHECK(X509_add1_reject_object(anchor,OBJ_nid2obj(NID_server_auth)));
    CHECK(PEM_write_bio_X509_AUX(aux,anchor));
    const char *pem=NULL;
    long size=BIO_get_mem_data(aux,&pem);
    CHECK(size>0 && tn_roots_parse_bundle(&bundle,(const unsigned char *)pem,(size_t)size)==0);
    CHECK(sk_X509_num(bundle.chain)==1);
    CHECK(X509_check_trust(sk_X509_value(bundle.chain,0),X509_TRUST_SSL_SERVER,0)==X509_TRUST_REJECTED);
    CHECK(BIO_reset(aux)==1);
    unsigned char *trailing=NULL;
    const int cert_len=i2d_X509(anchor,&trailing);
    CHECK(cert_len>0);
    trailing=OPENSSL_realloc(trailing,(size_t)cert_len+1);
    CHECK(trailing);
    trailing[cert_len]=0;
    CHECK(PEM_write_bio(aux,"CERTIFICATE","",trailing,cert_len+1));
    size=BIO_get_mem_data(aux,&pem);
    CHECK(size>0 && tn_roots_parse_bundle(&bundle,(const unsigned char *)pem,(size_t)size)==-2);
    OPENSSL_free(trailing);
    X509_free(anchor); BIO_free(aux); sk_X509_pop_free(bundle.chain,X509_free);
#ifdef _WIN32
    HCERTSTORE memory=CertOpenStore(CERT_STORE_PROV_MEMORY,0,0,CERT_STORE_CREATE_NEW_FLAG,NULL);
    CHECK(memory!=NULL);
    X509 *local=sk_X509_value(injected->chain,0);
    unsigned char *der=NULL;
    int length=i2d_X509(local,&der);
    CHECK(length>0);
    PCCERT_CONTEXT cert=NULL;
    CHECK(CertAddEncodedCertificateToStore(memory,X509_ASN_ENCODING,der,(DWORD)length,CERT_STORE_ADD_ALWAYS,&cert));
    char *identifiers[]={szOID_PKIX_KP_SERVER_AUTH};
    CERT_ENHKEY_USAGE usage={1,identifiers};
    CHECK(CertSetEnhancedKeyUsage(cert,&usage));
    CertFreeCertificateContext(cert);
    OPENSSL_free(der);
    tn_material captured={0};
    captured.chain=sk_X509_new_null();
    CHECK(captured.chain);
    size_t remaining=TN_ROOTS_BYTES;
    CHECK(tn_windows_capture_store(&captured,memory,0,&remaining)==0);
    CHECK(sk_X509_num(captured.chain)==1);
    CHECK(X509_check_trust(sk_X509_value(captured.chain,0),X509_TRUST_SSL_CLIENT,0)==X509_TRUST_REJECTED);
    CHECK(X509_check_trust(sk_X509_value(captured.chain,0),X509_TRUST_SSL_SERVER,0)==X509_TRUST_TRUSTED);
    sk_X509_pop_free(captured.chain,X509_free);

    int64_t governed=tn_tls_trust_new(1,BYTES(engine_ca_pem));
    CHECK(governed>0);
    tn_material *snapshot=(tn_material *)tn_obj(governed);
    snapshot->disallowed=sk_X509_new(tn_disallowed_order);
    CHECK(snapshot->disallowed);
    CHECK(tn_windows_capture_store(snapshot,memory,1,&remaining)==0);
    sk_X509_sort(snapshot->disallowed);
    CHECK(!tn_usable_system_roots(snapshot));
    CHECK(CertCloseStore(memory,CERT_CLOSE_STORE_CHECK_FLAG));

    int64_t governed_client=tn_tls_client_config(governed,BYTES("localhost"),T2025,0,0);
    CHECK(governed_client>0);
    tls_pair revoked=pair_new(0,0,0,T2025);
    tn_tls_release(revoked.client);
    revoked.client=tn_tls_context_new(governed_client);
    CHECK(revoked.client>0);
    handshake(&revoked,17); CHECK(revoked.cr==-5); destroy(&revoked);
    tn_tls_release(governed_client); tn_tls_release(governed);
#endif
    int64_t system=tn_tls_trust_system();
    CHECK(system>0 || system==-5);
    if(system>0) {
        tn_material *actual=(tn_material *)tn_obj(system);
        CHECK(sk_X509_num(actual->chain)>0);
        CHECK(tn_tls_clone(system)==system);
        tn_tls_release(system);
        int64_t from_system=tn_tls_client_config(system,BYTES("localhost"),T2025,0,0);
        int64_t identity=tn_tls_identity_new(1,BYTES(engine_leaf_pem),BYTES(engine_key_pem));
        CHECK(from_system>0 && identity>0);
        int64_t server=tn_tls_server_config(identity,T2025,0,0);
        CHECK(server>0);
        tls_pair pair={tn_tls_context_new(from_system),tn_tls_context_new(server),3,3,0};
        CHECK(pair.client>0 && pair.server>0);
        handshake(&pair,17); CHECK(pair.cr==-6); destroy(&pair);
        tn_tls_release(server); tn_tls_release(identity);
        tn_tls_release(from_system);
        printf("SYSTEM ROOTS PASS: %d anchors, custom CA isolated\n",sk_X509_num(actual->chain));
        tn_tls_release(system);
    } else {
        puts("SYSTEM ROOTS UNSUPPORTED: host has no configured anchors");
    }
    CHECK(sk_X509_num(injected->chain)==1 && !injected->disallowed);
    tn_tls_release(custom);
}

static int64_t fake_verification_seconds;
static unsigned verification_clock_reads;
static int64_t read_verification_clock(void) {
    verification_clock_reads++;
    return fake_verification_seconds;
}

static void system_clock_verification(void) {
    int64_t roots=tn_tls_trust_new(1,BYTES(engine_ca_pem));
    int64_t identity=tn_tls_identity_new(1,BYTES(engine_leaf_pem),BYTES(engine_key_pem));
    int64_t client_cert=tn_tls_identity_new(1,BYTES(engine_client_pem),BYTES(engine_key_pem));
    CHECK(roots>0 && identity>0 && client_cert>0);
    tn_verification_clock_for_test=read_verification_clock;
    verification_clock_reads=0;
    CHECK(tn_tls_client_config_options(roots,BYTES("localhost"),TN_TLS_SYSTEM_CLOCK,0,0,0,1)==-1);
    CHECK(tn_tls_server_config_options(identity,TN_TLS_SYSTEM_CLOCK,0,0,roots,1)==-1);

    int64_t live_client=tn_tls_client_config(roots,BYTES("localhost"),TN_TLS_SYSTEM_CLOCK,0,0);
    int64_t fixed_server=tn_tls_server_config(identity,T2025,0,0);
    CHECK(live_client>0 && fixed_server>0 && verification_clock_reads==0);
    fake_verification_seconds=T2025;
    tls_pair first={tn_tls_context_new(live_client),tn_tls_context_new(fixed_server),3,3,0};
    CHECK(first.client>0 && first.server>0 && verification_clock_reads==1);
    fake_verification_seconds=T2050;
    handshake(&first,17); CHECK(!first.cr && !first.sr);
    exchange(&first,0); destroy(&first);
    CHECK(verification_clock_reads==1);

    tls_pair later={tn_tls_context_new(live_client),tn_tls_context_new(fixed_server),3,3,0};
    CHECK(later.client>0 && later.server>0 && verification_clock_reads==2);
    handshake(&later,17); CHECK(later.cr==-8); destroy(&later);

    // mTLS on the server also verifies the peer against its own snapshot.
    int64_t fixed_client=tn_tls_client_config_options(roots,BYTES("localhost"),T2025,0,0,client_cert,0);
    int64_t live_server=tn_tls_server_config_options(identity,TN_TLS_SYSTEM_CLOCK,0,0,roots,0);
    CHECK(fixed_client>0 && live_server>0 && verification_clock_reads==2);
    tls_pair mutual={tn_tls_context_new(fixed_client),tn_tls_context_new(live_server),3,3,0};
    CHECK(mutual.client>0 && mutual.server>0 && verification_clock_reads==3);
    fake_verification_seconds=T2025;
    handshake(&mutual,17); CHECK(mutual.sr==-8); destroy(&mutual);

    fake_verification_seconds=-1;
    CHECK(tn_tls_context_new(live_client)==-17 && tn_tls_last_code()==0);
    CHECK(verification_clock_reads==4);
    tn_verification_clock_for_test=NULL;
    tn_tls_release(live_server); tn_tls_release(fixed_client);
    tn_tls_release(fixed_server); tn_tls_release(live_client);
    tn_tls_release(client_cert); tn_tls_release(identity); tn_tls_release(roots);
    puts("TLS CLOCK PASS: one snapshot per context; client/server expiry and invalid clock fail closed");
}

int main(int argc,char **argv) {
    CHECK(argc==2);
    if(!strcmp(argv[1],"mutual-resume")) {
        mutual_and_resume();
    } else if(!strcmp(argv[1],"provider-alloc")) {
        provider_allocation_failure();
    } else if(!strcmp(argv[1],"provider-rng")) {
        provider_rng_failure();
    } else if(!strcmp(argv[1],"provider-errors")) {
        provider_error_stack();
    } else if(!strcmp(argv[1],"alpn-alert")) {
        alpn_alert();
    } else if(!strcmp(argv[1],"budget")) {
        coalesced_budget();
    } else if(!strcmp(argv[1],"happy")) {
        successful_case(0,0,T2025,0); successful_case(0,1,T2025,0); raw_eof();
    } else if(!strcmp(argv[1],"concurrent")) {
#ifdef _WIN32
        HANDLE a=CreateThread(NULL,0,concurrent_worker,(void *)(intptr_t)T2025,0,NULL);
        HANDLE b=CreateThread(NULL,0,concurrent_worker,(void *)(intptr_t)T2035,0,NULL);
        CHECK(a && b); CHECK(WaitForSingleObject(a,60000)==WAIT_OBJECT_0 && WaitForSingleObject(b,60000)==WAIT_OBJECT_0);
        CloseHandle(a); CloseHandle(b);
#else
        pthread_t a,b; CHECK(!pthread_create(&a,NULL,concurrent_worker,(void *)(intptr_t)T2025)); CHECK(!pthread_create(&b,NULL,concurrent_worker,(void *)(intptr_t)T2035));
        CHECK(!pthread_join(a,NULL) && !pthread_join(b,NULL));
#endif
    } else if(!strcmp(argv[1],"nested")) {
        successful_case(1,0,T2025,1); successful_case(1,0,T2035,1);
    } else if(!strcmp(argv[1],"tamper")) {
        tls_pair p=pair_new(0,0,0,T2025); handshake(&p,1); CHECK(!p.cr && !p.sr); exchange(&p,1); CHECK(tn_ctx(p.server)->poisoned); destroy(&p);
    } else {
        successful_case(0,0,T2025,0); successful_case(0,1,T2025,0); raw_eof(); early_close(); ip_identity();
        tls_pair hrr=pair_new(0,0,0,T2025);
        CHECK(SSL_set1_groups_list(tn_ctx(hrr.server)->ssl,"P-384"));
        handshake(&hrr,1); CHECK(!hrr.cr && !hrr.sr); exchange(&hrr,0); destroy(&hrr);
        tls_pair p=pair_new(1,0,0,T2010); handshake(&p,17); CHECK(p.cr==-9); destroy(&p);
        p=pair_new(1,0,0,T2050); handshake(&p,17); CHECK(p.cr==-8); destroy(&p);
        p=pair_new(0,0,1,T2025);
        CHECK(SSL_set_tlsext_host_name(tn_ctx(p.client)->ssl,NULL));
        handshake(&p,17); CHECK(p.cr==-7); destroy(&p);
        system_clock_verification();
        platform_trust_snapshots();
        routed_server_and_rotation();
        required_revocation();
        buffered_tls_input();
    }
    CHECK(gc_brackets>0 || !strcmp(argv[1],"provider-errors")); puts("TLS ENGINE PASS: fixed clocks, owning pump, TLS1.3, authenticated records"); return 0;
}

