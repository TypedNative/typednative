/* TLS1.3 native pump. Every retained byte and object is native-owned.
 * Only tn_tls_* exports are the trusted boundary; callers serialize each context.
 * OpenSSL is used without mutable global clock/provider configuration. */
#ifndef TN_TLS_BRIDGE_H
#include "tls_bridge.h"
#endif
#include <stdlib.h>
#include <string.h>
#include <limits.h>
#include <errno.h>
#include <time.h>
#include <openssl/ssl.h>
#include <openssl/err.h>
#include <openssl/pem.h>
#include <openssl/x509v3.h>
#include <openssl/core_names.h>
#include <openssl/kdf.h>
#include <openssl/rand.h>
#include <openssl/randerr.h>
#include <openssl/proverr.h>
#include <openssl/evperr.h>
#ifdef _WIN32
#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif
#include <windows.h>
#define TN_THREAD_LOCAL __declspec(thread)
#else
#define TN_THREAD_LOCAL _Thread_local
#endif
#define TN_RECORD 16645u
#define TN_INPUT (TN_RECORD+16384u)
#define TN_PLAIN 16384u
#define TN_CERT_MAX 262144u
#define TN_HANDSHAKE_MAX 1048576u
#define TN_MAGIC 0x544e544cu
static TN_THREAD_LOCAL int64_t tn_code;
int64_t tn_tls_last_code(void) { return tn_code; }
static void tn_capture(void) {
    unsigned long first=ERR_peek_error();
    if(first) tn_code=(int64_t)(int32_t)first;
}
/* Only concrete provider failures override a caller's semantic fallback.
 * Inspect the WHOLE queue: ASN.1/EVP/SSL commonly wrap an earlier allocation or
 * RNG failure. Save its FIRST code before cleanup and never copy error strings.
 * This drains the queue; callers needing the final SSL reason snapshot it first.
 */
static int tn_provider_failure(int fallback,int resource,int entropy) {
    unsigned long code=ERR_peek_error();
    tn_code=(int64_t)(int32_t)code;
    int allocation=0,random=0;
    while((code=ERR_get_error())!=0) {
        int lib=ERR_GET_LIB(code),reason=ERR_GET_REASON(code);
        if(reason==ERR_R_MALLOC_FAILURE || (ERR_SYSTEM_ERROR(code) && reason==ENOMEM)) allocation=1;
        if(lib==ERR_LIB_RAND) {
            switch(reason) {
            case RAND_R_PRNG_NOT_SEEDED:
            case RAND_R_DRBG_NOT_INITIALISED:
            case RAND_R_ERROR_INITIALISING_DRBG:
            case RAND_R_ERROR_INSTANTIATING_DRBG:
            case RAND_R_ERROR_RETRIEVING_ENTROPY:
            case RAND_R_ERROR_RETRIEVING_NONCE:
            case RAND_R_GENERATE_ERROR:
            case RAND_R_IN_ERROR_STATE:
            case RAND_R_NOT_INSTANTIATED:
            case RAND_R_RESEED_ERROR:
            case RAND_R_RANDOM_POOL_IS_EMPTY:
            case RAND_R_SELFTEST_FAILURE: random=1; break;
            default: break;
            }
        } else if(lib==ERR_LIB_EVP && reason==EVP_R_GENERATE_ERROR) {
            /* In pinned 3.5.9 this reason is raised by EVP_RAND_generate. */
            random=1;
        } else if(lib==ERR_LIB_PROV) {
            switch(reason) {
            case PROV_R_ENTROPY_SOURCE_FAILED_CONTINUOUS_TESTS:
            case PROV_R_ERROR_INSTANTIATING_DRBG:
            case PROV_R_ERROR_RETRIEVING_ENTROPY:
            case PROV_R_ERROR_RETRIEVING_NONCE:
            case PROV_R_PARENT_CANNOT_GENERATE_RANDOM_NUMBERS:
            case PROV_R_PARENT_CANNOT_SUPPLY_ENTROPY_SEED:
            case PROV_R_RESEED_ERROR:
            case PROV_R_UNABLE_TO_RESEED: random=1; break;
            default: break;
            }
        }
    }
    return allocation ? resource : random ? entropy : fallback;
}
static void tn_wipe(void *p,size_t n) { if(p) OPENSSL_cleanse(p,n); }
typedef struct tn_object { uint32_t magic; int kind; volatile int64_t refs; } tn_object;
enum { TN_CRL_COUNT = 64, TN_CRL_BYTES = 8 * 1024 * 1024, TN_CRL_ENTRIES = 32768 };
typedef struct tn_material {
    tn_object base;
    STACK_OF(X509) *chain, *disallowed;
    STACK_OF(X509_CRL) *crls;
    struct tn_material *trust_source;
    EVP_PKEY *key;
} tn_material;
enum { TN_MAX_SNI_ROUTES = 64 };
typedef struct tn_sni_route {
    char name[254];
    tn_material *identity, *roots;
    X509_STORE *verify_store;
    STACK_OF(X509) *intermediates;
} tn_sni_route;
typedef struct tn_config {
    tn_object base; tn_material *material; int64_t seconds;
    char name[254];
    unsigned char ip[16]; size_t ip_len;
    unsigned char *alpn; size_t alpn_len;
    tn_material *peer_material;
    tn_sni_route *routes; size_t route_count;
    CRYPTO_RWLOCK *session_lock;
    SSL_CTX *session_context;
    SSL_SESSION *session;
} tn_config;
typedef struct tn_server_slot {
    tn_object base;
    CRYPTO_RWLOCK *lock;
    tn_config *current;
} tn_server_slot;
typedef struct tn_context {
    tn_object base; tn_config *config; SSL_CTX *options; SSL *ssl;
    const tn_sni_route *route;
    int route_selected;
    BIO *io, *network;
    unsigned char input[TN_INPUT], ready[TN_RECORD], output[TN_RECORD], plain[TN_PLAIN];
    unsigned char record_plain[TN_RECORD];
    size_t in_end,out_begin,out_end,ready_begin,ready_end,plain_begin,plain_end,result,read_maximum;
    size_t handshake_bytes,hs_remaining,cert_remaining,cert_list_remaining,cert_ext_remaining;
    unsigned char hs_header[4], cert_header[4]; unsigned hs_have,cert_have,cert_phase,cert_count;
    unsigned char hs_type;
    unsigned char hs_secret[32],app_secret[32],rx_key[16],rx_iv[12];
    uint64_t rx_sequence;
    int64_t verification_seconds;
    int hs_key,app_key,peer_finished,rx_epoch,record_stop;
    int eof,peer_closed,write_closed,shutdown_done,established,poisoned,operation,completed;
    int fatal,verify_error; unsigned findings;
    int budget_active,budget_bound;
    int64_t budget_token,budget_deadline;
    int (*budget_security_default)(const SSL *,const SSL_CTX *,int,int,int,void *,void *);
    void *budget_security_ex;
#ifdef TN_TLS_TESTING
    size_t budget_checks,budget_message_checks,budget_verify_runs,budget_security_denials;
    int budget_last_message;
#endif
} tn_context;
static tn_object *tn_obj(int64_t h) {
    tn_object *p=(tn_object *)(uintptr_t)h;
    return h>0 && p->magic==TN_MAGIC ? p : NULL;
}
static int tn_retain(tn_object *p) {
    int64_t old;
    do {
#ifdef _WIN32
        old=InterlockedCompareExchange64(&p->refs,0,0);
#else
        old=__atomic_load_n(&p->refs,__ATOMIC_RELAXED);
#endif
        if(old<=0 || old==INT64_MAX) return 0;
#ifdef _WIN32
    } while(InterlockedCompareExchange64(&p->refs,old+1,old)!=old);
#else
    } while(!__atomic_compare_exchange_n(&p->refs,&old,old+1,0,__ATOMIC_RELAXED,__ATOMIC_RELAXED));
#endif
    return 1;
}
static int64_t tn_unref(tn_object *p) {
#ifdef _WIN32
    return InterlockedDecrement64(&p->refs);
#else
    return __atomic_sub_fetch(&p->refs,1,__ATOMIC_ACQ_REL);
#endif
}
static int64_t tn_handle(void *p) { return (int64_t)(uintptr_t)p; }
static void tn_base(tn_object *p,int kind) { p->magic=TN_MAGIC; p->kind=kind; p->refs=1; }
static tn_context *tn_ctx(int64_t h) { tn_object *p=tn_obj(h); return p && p->kind==4 ? (tn_context *)p : NULL; }
/* Budget handles are native cancellation handles, never movable TN pointers.
 * The caller holds the token alive from set_budget through the next synchronous
 * operation. Every operation return, including argument/state rejection, clears
 * this borrowed scope via tn_budget_clear (the worker is in tls_stream.c). */
extern int64_t tn_cancel_is_set(int64_t token);
extern int64_t tn_clock_monotonic_ns(void);
static int tn_budget_check(tn_context *c) {
    if(!c) return -2;
    if(c->fatal) return c->fatal;
    if(!c->budget_active) return 0;
#ifdef TN_TLS_TESTING
    c->budget_checks++;
#endif
    if(c->budget_token && tn_cancel_is_set(c->budget_token)) c->fatal=-4;
    else if(c->budget_deadline>=0 && tn_clock_monotonic_ns()>=c->budget_deadline) c->fatal=-3;
    return c->fatal;
}
static void tn_budget_clear(tn_context *c) {
    if(c) { c->budget_active=0; c->budget_token=0; c->budget_deadline=-1; }
}
static void tn_budget_message_callback(int writing,int version,int content_type,const void *bytes,size_t length,SSL *ssl,void *arg) {
    tn_context *c=arg; (void)version; (void)ssl;
    if(!c || content_type!=SSL3_RT_HANDSHAKE) return;
#ifdef TN_TLS_TESTING
    if(!writing && length>=4) {
        c->budget_message_checks++;
        c->budget_last_message=((const unsigned char *)bytes)[0];
    }
#else
    (void)writing; (void)bytes; (void)length;
#endif
    /* OpenSSL reports a complete decoded message before its parser. A void
     * callback cannot interrupt that bounded parse. fatal gates verification,
     * further BIO reads, and publication; the worker checks again on return. */
    (void)tn_budget_check(c);
}
static void tn_budget_info_callback(const SSL *ssl,int where,int result) {
    (void)result;
    tn_context *c=SSL_get_app_data(ssl);
    if(c && (where&(SSL_CB_LOOP|SSL_CB_HANDSHAKE_DONE|SSL_CB_EXIT))) (void)tn_budget_check(c);
}
static int tn_budget_security_callback(const SSL *ssl,const SSL_CTX *ctx,int op,int bits,int nid,void *other,void *arg) {
    tn_context *c=arg;
    if(!c || tn_budget_check(c)) {
#ifdef TN_TLS_TESTING
        if(c) c->budget_security_denials++;
#endif
        return 0;
    }
    /* Preserve OpenSSL's security level/policy; this hook only adds a stop. */
    return c->budget_security_default && c->budget_security_default(ssl,ctx,op,bits,nid,other,c->budget_security_ex);
}
static int tn_budget_bind_callbacks(tn_context *c) {
    if(c->budget_bound) return 1;
    if(!c->ssl) return 0;
    c->budget_security_default=SSL_get_security_callback(c->ssl);
    if(!c->budget_security_default) return 0;
    c->budget_security_ex=SSL_get0_security_ex_data(c->ssl);
    SSL_set_msg_callback(c->ssl,tn_budget_message_callback);
    SSL_set_msg_callback_arg(c->ssl,c);
    SSL_set_info_callback(c->ssl,tn_budget_info_callback);
    SSL_set_security_callback(c->ssl,tn_budget_security_callback);
    SSL_set0_security_ex_data(c->ssl,c);
    c->budget_bound=1; return 1;
}
int64_t tn_tls_set_budget(int64_t handle,int64_t token,int64_t absolute_ns) {
    tn_context *c=tn_ctx(handle);
    if(!c) return -2;
    tn_budget_clear(c);
    if(c->poisoned) return -2;
    if(token<0 || absolute_ns< -1) return -1;
    if(!tn_budget_bind_callbacks(c)) return tn_provider_failure(-17,-15,-14);
    c->budget_token=token; c->budget_deadline=absolute_ns; c->budget_active=1;
    return 0;
}
int64_t tn_tls_clone(int64_t h) {
    tn_object *p=tn_obj(h); if(!p || p->kind==4) return -1;
    return tn_retain(p) ? h : -6;
}
void tn_tls_release(int64_t h) {
    tn_object *p=tn_obj(h); if(!p || tn_unref(p)) return;
    if(p->kind==1 || p->kind==2) {
        tn_material *m=(tn_material *)p;
        if(m->trust_source) tn_tls_release(tn_handle(m->trust_source));
        else {
            sk_X509_pop_free(m->chain,X509_free);
            sk_X509_pop_free(m->disallowed,X509_free);
        }
        sk_X509_CRL_pop_free(m->crls,X509_CRL_free);
        EVP_PKEY_free(m->key); tn_wipe(m,sizeof *m);
    } else if(p->kind==3) {
        tn_config *c=(tn_config *)p;
        SSL_SESSION_free(c->session);
        SSL_CTX_free(c->session_context);
        for(size_t i=0;i<c->route_count;i++) {
            tn_sni_route *route=&c->routes[i];
            sk_X509_free(route->intermediates);
            X509_STORE_free(route->verify_store);
            tn_tls_release(tn_handle(route->identity));
            tn_tls_release(tn_handle(route->roots));
        }
        free(c->routes);
        CRYPTO_THREAD_lock_free(c->session_lock);
        tn_tls_release(tn_handle(c->peer_material));
        tn_tls_release(tn_handle(c->material)); free(c->alpn); tn_wipe(c,sizeof *c);
    } else if(p->kind==4) {
        tn_context *c=(tn_context *)p;
        tn_budget_clear(c);
        SSL_free(c->ssl); BIO_free(c->network); SSL_CTX_free(c->options);
        tn_tls_release(tn_handle(c->config)); tn_wipe(c,sizeof *c);
    } else if(p->kind==5) {
        tn_server_slot *slot=(tn_server_slot *)p;
        tn_tls_release(tn_handle(slot->current));
        CRYPTO_THREAD_lock_free(slot->lock);
    }
    free(p);
}
static int tn_time_shape(int64_t seconds) {
    if(seconds<0 || seconds>INT64_C(32535215999)) return -1;
    if(sizeof(time_t)<8 || (int64_t)(time_t)seconds!=seconds) return -5;
    return 0;
}
int64_t tn_tls_time_check(int64_t seconds) {
    int shape=tn_time_shape(seconds);
    if(shape) return shape;
    ERR_clear_error();
    ASN1_TIME *t=ASN1_TIME_set(NULL,(time_t)seconds);
    if(!t) return tn_provider_failure(-5,-6,-7); ASN1_TIME_free(t); return 0;
}
static int tn_space(unsigned char c) { return c==' ' || c=='\t' || c=='\n' || c=='\r' || c=='\f' || c=='\v'; }
static int tn_der_complete(const unsigned char *p, size_t n) {
    if(n<2 || p[0]!=0x30) return 0;
    size_t at=2,len=p[1];
    if(len&128) {
        size_t count=len&127; len=0;
        if(!count || count>sizeof(size_t) || count>n-2 || !p[2]) return 0;
        for(size_t i=0;i<count;i++) { if(len>SIZE_MAX/256) return 0; len=len*256+p[at++]; }
        if(len<128) return 0;
    }
    return len==n-at;
}
/* Preflight the ENTIRE vector before provider allocation/parsing. */
static int tn_chain_preflight(int pem,const unsigned char *p,size_t n,size_t max_count,size_t max_total) {
    if(!p || !n) return -1;
    if(n>max_total+(pem ? 0 : 4*max_count)) return -6;
    size_t at=0,count=0,total=0;
    const char begin[]="-----BEGIN CERTIFICATE-----",end[]="-----END CERTIFICATE-----";
    while(at<n) {
        size_t length;
        if(pem) {
            while(at<n && tn_space(p[at])) at++;
            if(at==n) break;
            size_t start=at;
            if(n-at<sizeof begin-1 || memcmp(p+at,begin,sizeof begin-1)) return -2;
            at+=sizeof begin-1;
            while(at<n && !(n-at>=sizeof end-1 && !memcmp(p+at,end,sizeof end-1))) {
                if(!p[at]) return -2;
                at++;
            }
            if(at==n) return -2;
            at+=sizeof end-1; length=at-start;
        } else {
            if(n-at<4) return -2;
            length=((size_t)p[at]<<24)|((size_t)p[at+1]<<16)|((size_t)p[at+2]<<8)|p[at+3]; at+=4;
            if(length>TN_CERT_MAX) return -6;
            if(!length || length>n-at) return -2;
            if(!tn_der_complete(p+at,length)) return -2;
            at+=length;
        }
        if(length>TN_CERT_MAX || ++count>max_count || length>max_total-total) return -6;
        total+=length;
    }
    return count ? 0 : -1;
}
/* DNS grammar rejects numeric IPv4 literals, and every IPv6 syntax character. */
static int tn_dns(char out[254],const unsigned char *p,size_t n) {
    if(!p || !n || n>253) return 0;
    size_t label=0; int numeric=1; unsigned dots=0,octet=0; int ipv4=1;
    for(size_t i=0;i<n;i++) {
        unsigned char c=p[i];
        if(c>='A' && c<='Z') c=(unsigned char)(c+32);
        if(c=='.') { if(!label || p[i-1]=='-') return 0; label=0; dots++; if(octet>255) ipv4=0; octet=0; }
        else {
            if(!((c>='a' && c<='z') || (c>='0' && c<='9') || c=='-')) return 0;
            if(!label && c=='-') return 0;
            if(++label>63) return 0;
            if(c<'0' || c>'9') numeric=0;
            else if(octet<=255) octet=octet*10+(unsigned)(c-'0');
        }
        out[i]=(char)c;
    }
    if(!label || out[n-1]=='-' || (numeric && dots==3 && ipv4 && octet<=255)) return 0;
    out[n]=0; return 1;
}
static int tn_key_profile(EVP_PKEY *key) {
    if(!key) return 0;
    int bits=EVP_PKEY_get_bits(key);
    if(EVP_PKEY_is_a(key,"RSA") || EVP_PKEY_is_a(key,"RSA-PSS")) return bits>=2048 && bits<=4096;
    if(!EVP_PKEY_is_a(key,"EC")) return 0;
    char group[80],encoding[32]; size_t length=0; int explicit_parameters=0;
    if(EVP_PKEY_get_utf8_string_param(key,OSSL_PKEY_PARAM_EC_ENCODING,encoding,sizeof encoding,&length) && strcmp(encoding,"named_curve")) return 0;
    if(EVP_PKEY_get_int_param(key,OSSL_PKEY_PARAM_EC_DECODED_FROM_EXPLICIT_PARAMS,&explicit_parameters) && explicit_parameters) return 0;
    if(!EVP_PKEY_get_utf8_string_param(key,OSSL_PKEY_PARAM_GROUP_NAME,group,sizeof group,&length)) return 0;
    return (bits==256 && (!strcmp(group,"prime256v1") || !strcmp(group,"P-256"))) ||
           (bits==384 && (!strcmp(group,"secp384r1") || !strcmp(group,"P-384")));
}
static int tn_cert_profile(X509 *cert) {
    int md=0,pk=0,bits=0; uint32_t flags=0;
    return tn_key_profile(X509_get0_pubkey(cert)) && X509_get_signature_info(cert,&md,&pk,&bits,&flags) &&
        (md==NID_sha256 || md==NID_sha384) &&
        (pk==NID_rsaEncryption || pk==NID_rsassaPss || pk==NID_X9_62_id_ecPublicKey);
}
static int tn_ca(X509 *cert) {
    BASIC_CONSTRAINTS *bc=X509_get_ext_d2i(cert,NID_basic_constraints,NULL,NULL);
    int good=bc && bc->ca; BASIC_CONSTRAINTS_free(bc);
    if(!good) return 0;
    ASN1_BIT_STRING *ku=X509_get_ext_d2i(cert,NID_key_usage,NULL,NULL);
    if(ku) { good=ASN1_BIT_STRING_get_bit(ku,5); ASN1_BIT_STRING_free(ku); }
    else if(X509_get_ext_by_NID(cert,NID_key_usage,-1)>=0) good=0;
    return good;
}
static int tn_parse_chain(tn_material *m,int pem,const unsigned char *p,size_t n) {
    size_t at=0;
    while(at<n) {
        X509 *cert=NULL;
        if(pem) {
            while(at<n && tn_space(p[at])) at++;
            if(at==n) break;
            const char ending[]="-----END CERTIFICATE-----";
            size_t end=at;
            while(end<n && !(n-end>=sizeof ending-1 && !memcmp(p+end,ending,sizeof ending-1))) end++;
            end+=sizeof ending-1;
            ERR_clear_error();
            BIO *b=BIO_new_mem_buf(p+at,(int)(end-at));
            if(!b) return tn_provider_failure(-6,-6,-7);
            char *label=NULL,*header=NULL; unsigned char *der=NULL; long length=0;
            int parsed=b && PEM_read_bio(b,&label,&header,&der,&length);
            if(parsed && label && !strcmp(label,"CERTIFICATE") && header && !*header && length>0 && tn_der_complete(der,(size_t)length)) {
                const unsigned char *cursor=der;
                cert=d2i_X509(NULL,&cursor,length);
                if(cert && cursor!=der+length) { X509_free(cert); cert=NULL; }
            }
            int parse_error=cert ? 0 : tn_provider_failure(-2,-6,-7);
            OPENSSL_free(label); OPENSSL_free(header); OPENSSL_free(der); BIO_free(b); at=end;
            if(parse_error) return parse_error;
        } else {
            size_t len=((size_t)p[at]<<24)|((size_t)p[at+1]<<16)|((size_t)p[at+2]<<8)|p[at+3]; at+=4;
            ERR_clear_error();
            const unsigned char *cursor=p+at; cert=d2i_X509(NULL,&cursor,(long)len);
            if(cert && cursor!=p+at+len) { X509_free(cert); cert=NULL; } at+=len;
        }
        if(!cert) return tn_provider_failure(-2,-6,-7);
        ERR_clear_error();
        if(!tn_cert_profile(cert)) { int r=tn_provider_failure(-5,-6,-7); X509_free(cert); return r; }
        ERR_clear_error();
        if(m->base.kind==1 && !tn_ca(cert)) { int r=tn_provider_failure(-2,-6,-7); X509_free(cert); return r; }
        ERR_clear_error();
        if(!sk_X509_push(m->chain,cert)) { int r=tn_provider_failure(-6,-6,-7); X509_free(cert); return r; }
    }
    return 0;
}
/* Read a DER TLV without allocating. */
static int tn_tlv(const unsigned char *p,size_t n,unsigned *tag,size_t *head,size_t *len) {
    if(n<2) return 0;
    *tag=p[0]; *head=2; *len=p[1];
    if(*len&128) {
        size_t k=*len&127; *len=0;
        if(!k || k>sizeof(size_t) || k>n-2 || !p[2]) return 0;
        while(k--) { if(*len>SIZE_MAX/256) return 0; *len=*len*256+p[(*head)++]; }
        if(*len<128) return 0;
    }
    return *len<=n-*head;
}
static int tn_key_container(const unsigned char *p,size_t n) {
    unsigned tag; size_t h,len;
    if(!tn_der_complete(p,n) || !tn_tlv(p,n,&tag,&h,&len)) return -3;
    p+=h; n=len;
    if(!tn_tlv(p,n,&tag,&h,&len)) return -3;
    if(tag==0x30) return -5; /* EncryptedPrivateKeyInfo or public SPKI. */
    if(tag!=2 || !len) return -3;
    size_t next=h+len; if(next>=n || !tn_tlv(p+next,n-next,&tag,&h,&len)) return -3;
    if(tag==2) return 1; /* PKCS#1 */
    if(tag==0x30) return 2; /* PKCS#8 */
    if(tag==4) { /* SEC1: optional EC parameters must be a named OID. */
        next+=h+len;
        while(next<n) {
            if(!tn_tlv(p+next,n-next,&tag,&h,&len)) return -3;
            if(tag==0xa0 && (len<2 || p[next+h]!=6)) return -5;
            next+=h+len;
        }
        return 3;
    }
    return -3;
}
static int tn_parse_key(tn_material *m,int pem,const unsigned char *p,size_t n) {
    ERR_clear_error();
    unsigned char *decoded=NULL; long decoded_len=0; char *label=NULL,*header=NULL; BIO *b=NULL;
    const unsigned char *der=p; size_t len=n; int expected=0,r=0;
    if(pem) {
        size_t start=0,end=n;
        while(start<n && tn_space(p[start])) start++;
        while(end>start && tn_space(p[end-1])) end--;
        const char *labels[]={"PRIVATE KEY","RSA PRIVATE KEY","EC PRIVATE KEY"};
        for(int i=0;i<3;i++) {
            char begin[48],finish[48]; size_t z=strlen(labels[i]);
            memcpy(begin,"-----BEGIN ",11); memcpy(begin+11,labels[i],z); memcpy(begin+11+z,"-----",6);
            memcpy(finish,"-----END ",9); memcpy(finish+9,labels[i],z); memcpy(finish+9+z,"-----",6);
            if(end-start>=strlen(begin)+strlen(finish) && !memcmp(p+start,begin,strlen(begin))) {
                size_t at=start+strlen(begin);
                while(at<end && !(end-at>=strlen(finish) && !memcmp(p+at,finish,strlen(finish)))) at++;
                if(at+strlen(finish)!=end || memchr(p+start,0,end-start)) return -3;
                expected=i==0 ? 2 : i==1 ? 1 : 3; break;
            }
        }
        if(!expected) {
            const char *unsupported[]={"-----BEGIN ENCRYPTED PRIVATE KEY-----","-----BEGIN OPENSSH PRIVATE KEY-----","-----BEGIN PUBLIC KEY-----","-----BEGIN RSA PUBLIC KEY-----","-----BEGIN EC PARAMETERS-----"};
            for(size_t i=0;i<sizeof unsupported/sizeof unsupported[0];i++)
                if(end-start>=strlen(unsupported[i]) && !memcmp(p+start,unsupported[i],strlen(unsupported[i]))) return -5;
            return -3;
        }
        b=BIO_new_mem_buf(p+start,(int)(end-start));
        if(!b) return tn_provider_failure(-6,-6,-7);
        if(!PEM_read_bio(b,&label,&header,&decoded,&decoded_len) || decoded_len<=0) { r=-3; goto cleanup; }
        if(header && *header) { r=-5; goto cleanup; }
        der=decoded; len=(size_t)decoded_len;
    }
    r=tn_key_container(der,len); if(r<0) goto cleanup;
    if(expected && r!=expected) { r=-3; goto cleanup; }
    {
        const unsigned char *cursor=der;
        m->key=d2i_AutoPrivateKey(NULL,&cursor,(long)len);
        if(!m->key || cursor!=der+len) { r=-3; goto cleanup; }
    }
    ERR_clear_error();
    if(!tn_key_profile(m->key)) { r=-5; goto cleanup; }
    ERR_clear_error();
    {
        EVP_PKEY_CTX *check=EVP_PKEY_CTX_new_from_pkey(NULL,m->key,NULL);
        if(!check) { r=-8; goto cleanup; }
        int good=EVP_PKEY_private_check(check)>0 && EVP_PKEY_pairwise_check(check)>0;
        EVP_PKEY_CTX_free(check);
        if(!good) { r=-3; goto cleanup; }
    }
    ERR_clear_error();
    r=X509_check_private_key(sk_X509_value(m->chain,0),m->key)==1 ? 0 : -4;
cleanup:
    if(r) r=tn_provider_failure(r,-6,-7);
    OPENSSL_clear_free(decoded,decoded_len>0 ? (size_t)decoded_len : 0);
    OPENSSL_free(label); OPENSSL_free(header); BIO_free(b); return r;
}
static int64_t tn_material_impl(int pem,int kind,const unsigned char *chain,size_t n,const unsigned char *key,size_t key_len) {
    ERR_clear_error();
    tn_material *m=calloc(1,sizeof *m); if(!m) return -6;
    tn_base(&m->base,kind); m->chain=sk_X509_new_null();
    int r=m->chain ? tn_parse_chain(m,pem,chain,n) : tn_provider_failure(-6,-6,-7);
    if(!r && kind==2) r=tn_parse_key(m,pem,key,key_len);
    if(r) { tn_tls_release(tn_handle(m)); return r; }
    return tn_handle(m);
}
static int tn_alpn(tn_config *c,const unsigned char *p,size_t n) {
    if(n>65535) return -6;
    if(!p && n) return -1;
    size_t at=0;
    while(at<n) {
        size_t start=at,len=p[at++];
        if(!len || len>n-at || memchr(p+at,0,len)) return -1;
        for(size_t earlier=0;earlier<start;) {
            size_t size=p[earlier++];
            if(size==len && !memcmp(p+earlier,p+at,len)) return -1;
            earlier+=size;
        }
        at+=len;
    }
    if(n) { c->alpn=malloc(n); if(!c->alpn) return -6; memcpy(c->alpn,p,n); c->alpn_len=n; }
    return 0;
}
static int64_t tn_config_new(int64_t material,int server,uintptr_t name,uintptr_t name_len,int64_t seconds,uintptr_t alpn,uintptr_t alpn_len,int ip) {
    tn_object *m=tn_obj(material); if(!m || m->kind!=(server ? 2 : 1)) return -1;
    int r=seconds==TN_TLS_SYSTEM_CLOCK ? 0 : (int)tn_tls_time_check(seconds);
    if(r) return r;
    char dns[254]={0};
    if(ip) {
        if(server || !name || (name_len!=4 && name_len!=16)) return -1;
    } else if(!server && !tn_dns(dns,(const unsigned char *)name,name_len)) return -1;
    tn_config *c=calloc(1,sizeof *c); if(!c) return -6;
    tn_base(&c->base,3);
    if(!tn_retain(m)) { free(c); return -6; }
    c->material=(tn_material *)m; c->seconds=seconds; memcpy(c->name,dns,sizeof dns);
    if(ip) { memcpy(c->ip,(const void *)name,name_len); c->ip_len=name_len; }
    r=tn_alpn(c,(const unsigned char *)alpn,alpn_len);
    if(r) { tn_tls_release(tn_handle(c)); return r; } return tn_handle(c);
}
static int64_t tn_config_options(int64_t config,int64_t peer_material,int kind,int64_t resume) {
    if(config<0) return config;
    tn_config *c=(tn_config *)tn_obj(config);
    int error=-1;
    if(resume!=0 && resume!=1) goto failed;
    if(resume && (c->seconds==TN_TLS_SYSTEM_CLOCK || c->material->crls)) goto failed;
    if(peer_material) {
        tn_object *p=tn_obj(peer_material);
        if(!p || p->kind!=kind) goto failed;
        if(resume && ((tn_material *)p)->crls) goto failed;
        error=-6;
        if(!tn_retain(p)) goto failed;
        c->peer_material=(tn_material *)p;
    }
    if(resume && !(c->session_lock=CRYPTO_THREAD_lock_new())) {
        error=-6; goto failed;
    }
    return config;
failed:
    tn_tls_release(config); return error;
}
int64_t tn_tls_client_config_options(int64_t roots,uintptr_t name,uintptr_t name_len,int64_t seconds,uintptr_t alpn,uintptr_t alpn_len,int64_t identity,int64_t resume) {
    return tn_config_options(tn_config_new(roots,0,name,name_len,seconds,alpn,alpn_len,0),identity,2,resume);
}
int64_t tn_tls_client_config_ip(int64_t roots,uintptr_t ip,uintptr_t ip_len,int64_t seconds,uintptr_t alpn,uintptr_t alpn_len,int64_t identity,int64_t resume) {
    return tn_config_options(tn_config_new(roots,0,ip,ip_len,seconds,alpn,alpn_len,1),identity,2,resume);
}
int64_t tn_tls_server_config_options(int64_t identity,int64_t seconds,uintptr_t alpn,uintptr_t alpn_len,int64_t roots,int64_t resume) {
    return tn_config_options(tn_config_new(identity,1,0,0,seconds,alpn,alpn_len,0),roots,1,resume);
}
int64_t tn_tls_client_config(int64_t roots,uintptr_t name,uintptr_t name_len,int64_t seconds,uintptr_t alpn,uintptr_t alpn_len) {
    return tn_config_new(roots,0,name,name_len,seconds,alpn,alpn_len,0);
}
int64_t tn_tls_server_config(int64_t identity,int64_t seconds,uintptr_t alpn,uintptr_t alpn_len) {
    return tn_config_new(identity,1,0,0,seconds,alpn,alpn_len,0);
}
/* Native-only key callback. It never logs or exports secret material. A second,
 * standard-EVP record authentication pass enforces TLS.4.4 BEFORE SSL sees bytes.
 * SSL remains the sole transcript/authentication/plaintext authority. */
static int tn_expand(const unsigned char secret[32],const char *label,unsigned char *out,size_t n) {
    unsigned char info[64]; size_t l=strlen(label),at=0,done=n;
    if(l>40 || n>65535) return 0;
    info[at++]=(unsigned char)(n>>8); info[at++]=(unsigned char)n;
    info[at++]=(unsigned char)(6+l); memcpy(info+at,"tls13 ",6); at+=6;
    memcpy(info+at,label,l); at+=l; info[at++]=0;
    EVP_PKEY_CTX *k=EVP_PKEY_CTX_new_id(EVP_PKEY_HKDF,NULL);
    int ok=k && EVP_PKEY_derive_init(k)>0 && EVP_PKEY_CTX_hkdf_mode(k,EVP_PKEY_HKDEF_MODE_EXPAND_ONLY)>0 &&
        EVP_PKEY_CTX_set_hkdf_md(k,EVP_sha256())>0 && EVP_PKEY_CTX_set1_hkdf_key(k,secret,32)>0 &&
        EVP_PKEY_CTX_add1_hkdf_info(k,info,(int)at)>0 && EVP_PKEY_derive(k,out,&done)>0 && done==n;
    EVP_PKEY_CTX_free(k); tn_wipe(info,sizeof info); return ok;
}
static int tn_receive_key(tn_context *c,int epoch) {
    unsigned char key[16],iv[12]; const unsigned char *secret=epoch==1 ? c->hs_secret : c->app_secret;
    int ok=tn_expand(secret,"key",key,sizeof key) && tn_expand(secret,"iv",iv,sizeof iv);
    if(ok && (c->rx_epoch!=epoch || CRYPTO_memcmp(key,c->rx_key,sizeof key) || CRYPTO_memcmp(iv,c->rx_iv,sizeof iv))) {
        memcpy(c->rx_key,key,sizeof key); memcpy(c->rx_iv,iv,sizeof iv); c->rx_sequence=0; c->rx_epoch=epoch;
    }
    tn_wipe(key,sizeof key); tn_wipe(iv,sizeof iv); return ok;
}
static int tn_hex(unsigned char c) {
    if(c>='0' && c<='9') return c-'0'; if(c>='a' && c<='f') return c-'a'+10; if(c>='A' && c<='F') return c-'A'+10; return -1;
}
static void tn_secret(const SSL *ssl,const char *line) {
    tn_context *c=SSL_get_app_data(ssl); if(!c) return;
    const char *hand=c->config->material->base.kind==1 ? "SERVER_HANDSHAKE_TRAFFIC_SECRET" : "CLIENT_HANDSHAKE_TRAFFIC_SECRET";
    const char *app=c->config->material->base.kind==1 ? "SERVER_TRAFFIC_SECRET_" : "CLIENT_TRAFFIC_SECRET_";
    int epoch=0;
    if(!strncmp(line,hand,strlen(hand)) && line[strlen(hand)]==' ') epoch=1;
    else if(!strncmp(line,app,strlen(app)) && (line[strlen(app)]=='0' || line[strlen(app)]=='N') && line[strlen(app)+1]==' ') epoch=2;
    if(!epoch) return;
    const char *p=strchr(line,' '); if(!p || !(p=strchr(p+1,' '))) { c->fatal=-17; return; } p++;
    if(strlen(p)!=64) { c->fatal=-17; return; }
    unsigned char decoded[32];
    for(size_t i=0;i<32;i++) { int a=tn_hex((unsigned char)p[2*i]),b=tn_hex((unsigned char)p[2*i+1]); if(a<0 || b<0) { tn_wipe(decoded,sizeof decoded); c->fatal=-17; return; } decoded[i]=(unsigned char)(a*16+b); }
    if(epoch==1) { memcpy(c->hs_secret,decoded,32); c->hs_key=1; }
    else { memcpy(c->app_secret,decoded,32); c->app_key=1; }
    tn_wipe(decoded,sizeof decoded);
}
static size_t tn_u24(const unsigned char *p) { return ((size_t)p[0]<<16)|((size_t)p[1]<<8)|p[2]; }
static int tn_certificate_byte(tn_context *c,unsigned char byte) {
    if(c->cert_phase>=2) {
        if(!c->cert_list_remaining) return -5;
        c->cert_list_remaining--;
    }
    switch(c->cert_phase) {
    case 0:
        if(byte) return -5; /* Initial Certificate context is empty. */
        c->cert_phase=1; c->cert_have=0; break;
    case 1:
        c->cert_header[c->cert_have++]=byte;
        if(c->cert_have==3) {
            c->cert_list_remaining=tn_u24(c->cert_header);
            if(c->cert_list_remaining!=c->hs_remaining-1) return -5;
            c->cert_phase=2; c->cert_have=0;
        }
        break;
    case 2:
        c->cert_header[c->cert_have++]=byte;
        if(c->cert_have==3) {
            c->cert_remaining=tn_u24(c->cert_header); c->cert_have=0;
            if(c->cert_remaining>TN_CERT_MAX || ++c->cert_count>16) return -15;
            if(!c->cert_remaining || c->cert_remaining>c->cert_list_remaining) return -5;
            c->cert_phase=3;
        }
        break;
    case 3:
        if(!--c->cert_remaining) { c->cert_phase=4; c->cert_have=0; }
        break;
    case 4:
        c->cert_header[c->cert_have++]=byte;
        if(c->cert_have==2) {
            c->cert_ext_remaining=((size_t)c->cert_header[0]<<8)|c->cert_header[1]; c->cert_have=0;
            if(c->cert_ext_remaining>c->cert_list_remaining) return -5;
            c->cert_phase=c->cert_ext_remaining ? 5 : 2;
        }
        break;
    case 5:
        if(!--c->cert_ext_remaining) c->cert_phase=2;
        break;
    default: return -17;
    }
    return 0;
}
static int tn_handshake_guard(tn_context *c,const unsigned char *p,size_t n) {
    for(size_t i=0;i<n;i++) {
        unsigned char byte=p[i];
        if(!c->hs_remaining) {
            c->hs_header[c->hs_have++]=byte;
            if(c->hs_have<4) continue;
            size_t len=tn_u24(c->hs_header+1); c->hs_type=c->hs_header[0]; c->hs_have=0;
            if(!c->peer_finished) {
                if(len>TN_HANDSHAKE_MAX-4 || len+4>TN_HANDSHAKE_MAX-c->handshake_bytes) return -15;
                /* Charge announced decoded size before passing even its header
                 * to SSL's accumulating message buffer. No ciphertext estimate. */
                c->handshake_bytes+=len+4;
            }
            if(c->hs_type==SSL3_MT_CERTIFICATE) { c->cert_phase=0; c->cert_have=0; c->cert_count=0; c->cert_list_remaining=0; }
            c->hs_remaining=len;
            if(!len && (c->hs_type==SSL3_MT_CERTIFICATE || c->hs_type==SSL3_MT_FINISHED)) return -5;
            continue;
        }
        if(c->hs_type==SSL3_MT_CERTIFICATE) { int r=tn_certificate_byte(c,byte); if(r) return r; }
        c->hs_remaining--;
        if(!c->hs_remaining) {
            if(c->hs_type==SSL3_MT_CERTIFICATE && (!c->cert_count || c->cert_list_remaining || c->cert_phase!=2 || c->cert_have)) return -5;
            if(c->hs_type==SSL3_MT_FINISHED) c->peer_finished=1;
            if(c->hs_type==SSL3_MT_KEY_UPDATE) {
                if(!c->peer_finished || !c->app_key) return -12;
                unsigned char next[32];
                if(!tn_expand(c->app_secret,"traffic upd",next,sizeof next)) { int r=tn_provider_failure(-17,-15,-14); tn_wipe(next,sizeof next); return r; }
                memcpy(c->app_secret,next,32); tn_wipe(next,sizeof next);
            }
        }
    }
    return 0;
}
static int tn_record_guard(tn_context *c,const unsigned char *record,size_t n) {
    int stopped=tn_budget_check(c); if(stopped) return stopped;
    const unsigned char *p=record+5; size_t length=n-5; int type=record[0];
    if(type==SSL3_RT_APPLICATION_DATA) {
        int epoch=c->peer_finished ? 2 : 1;
        if(length<17 || length>16640 || (epoch==1 ? !c->hs_key : !c->app_key)) return -12;
        if(!tn_receive_key(c,epoch)) return tn_provider_failure(-17,-15,-14);
        if(c->rx_sequence==UINT64_MAX) return -12;
        unsigned char nonce[12]; memcpy(nonce,c->rx_iv,12);
        uint64_t seq=c->rx_sequence++;
        for(unsigned i=0;i<8;i++) nonce[11-i]^=(unsigned char)(seq>>(8*i));
        EVP_CIPHER_CTX *aead=EVP_CIPHER_CTX_new(); int made=0,tail=0;
        if(!aead) { int r=tn_provider_failure(-15,-15,-14); tn_wipe(nonce,sizeof nonce); return r; }
        int ok=EVP_DecryptInit_ex(aead,EVP_aes_128_gcm(),NULL,NULL,NULL)>0 &&
            EVP_CIPHER_CTX_ctrl(aead,EVP_CTRL_AEAD_SET_IVLEN,12,NULL)>0 &&
            EVP_DecryptInit_ex(aead,NULL,NULL,c->rx_key,nonce)>0 &&
            EVP_DecryptUpdate(aead,NULL,&made,record,5)>0 &&
            EVP_DecryptUpdate(aead,c->record_plain,&made,p,(int)(length-16))>0 &&
            EVP_CIPHER_CTX_ctrl(aead,EVP_CTRL_AEAD_SET_TAG,16,(void *)(p+length-16))>0 &&
            EVP_DecryptFinal_ex(aead,c->record_plain+made,&tail)>0;
        EVP_CIPHER_CTX_free(aead); tn_wipe(nonce,sizeof nonce);
        if(!ok) { int r=tn_provider_failure(-12,-15,-14); tn_wipe(c->record_plain,sizeof c->record_plain); return r; }
        length=(size_t)(made+tail); p=c->record_plain;
        while(length && !p[length-1]) length--;
        if(!length) { tn_wipe(c->record_plain,sizeof c->record_plain); return -12; }
        type=p[--length];
        if(length>16384) { tn_wipe(c->record_plain,sizeof c->record_plain); return -12; }
    } else if(length>16384) return -12;
    int r=0;
    if(type==SSL3_RT_HANDSHAKE) r=tn_handshake_guard(c,p,length);
    else if(type==SSL3_RT_CHANGE_CIPHER_SPEC && (length!=1 || p[0]!=1)) r=-12;
    else if(type!=SSL3_RT_CHANGE_CIPHER_SPEC && type!=SSL3_RT_ALERT && type!=SSL3_RT_APPLICATION_DATA) r=-12;
    tn_wipe(c->record_plain,sizeof c->record_plain); return r;
}
/* A bounded memory BIO. Read exposes at most one authenticated/preflighted
 * ciphertext record per exported step; no callback enters TypedNative. */
static int tn_bio_create(BIO *b) { BIO_set_init(b,1); BIO_set_data(b,NULL); return 1; }
static int tn_bio_destroy(BIO *b) { if(b) { BIO_set_data(b,NULL); BIO_set_init(b,0); } return 1; }
static int tn_bio_read(BIO *b,char *out,int maximum) {
    tn_context *c=BIO_get_data(b); BIO_clear_retry_flags(b);
    if(c && tn_budget_check(c)) return 0;
    if(!c || c->fatal || maximum<=0) return 0;
    if(c->ready_begin==c->ready_end) {
        if(c->record_stop) { BIO_set_retry_read(b); return -1; }
        if(c->in_end<5) { if(c->eof && !c->in_end) return 0; if(c->eof) { c->fatal=-13; return 0; } BIO_set_retry_read(b); return -1; }
        size_t length=((size_t)c->input[3]<<8)|c->input[4];
        if(length>16640 || (c->input[0]!=SSL3_RT_APPLICATION_DATA && length>16384)) { c->fatal=-12; return 0; }
        size_t record_len=length+5;
        if(c->in_end<record_len) { if(c->eof) { c->fatal=-13; return 0; } BIO_set_retry_read(b); return -1; }
        int r=tn_record_guard(c,c->input,record_len);
        if(!r) r=tn_budget_check(c);
        if(r) { c->fatal=r; return 0; }
        memcpy(c->ready,c->input,record_len); c->ready_begin=0; c->ready_end=record_len;
        memmove(c->input,c->input+record_len,c->in_end-record_len); c->in_end-=record_len;
        c->record_stop=1;
    }
    size_t n=c->ready_end-c->ready_begin; if(n>(size_t)maximum) n=(size_t)maximum;
    memcpy(out,c->ready+c->ready_begin,n); tn_wipe(c->ready+c->ready_begin,n); c->ready_begin+=n;
    if(c->ready_begin==c->ready_end) c->ready_begin=c->ready_end=0;
    return (int)n;
}
static int tn_bio_write(BIO *b,const char *p,int length) {
    tn_context *c=BIO_get_data(b); BIO_clear_retry_flags(b);
    if(!c || length<=0) return 0;
    /* SNI/ALPN callbacks abort OpenSSL's current handshake with a fatal alert.
     * Permit that bounded encrypted alert to be queued; the poisoned wrapper
     * decides whether its ORIGINAL budget permits a best-effort drain. */
    int callback_alert=c->fatal==-10 || c->fatal==-11;
    if(!callback_alert && tn_budget_check(c)) return 0;
    if(c->fatal && !callback_alert) return 0;
    if(c->out_begin==c->out_end) c->out_begin=c->out_end=0;
    size_t n=(size_t)length,room=TN_RECORD-c->out_end;
    if(!room) { BIO_set_retry_write(b); return -1; }
    if(n>room) n=room; memcpy(c->output+c->out_end,p,n); c->out_end+=n; return (int)n;
}
static long tn_bio_ctrl(BIO *b,int cmd,long num,void *ptr) {
    tn_context *c=BIO_get_data(b); (void)num; (void)ptr;
    if(cmd==BIO_CTRL_FLUSH) return 1;
    if(cmd==BIO_CTRL_EOF) return c && c->eof && !c->in_end && c->ready_begin==c->ready_end;
    if(cmd==BIO_CTRL_PENDING) return c ? (long)(c->in_end+c->ready_end-c->ready_begin) : 0;
    if(cmd==BIO_CTRL_WPENDING) return c ? (long)(c->out_end-c->out_begin) : 0;
    return 0;
}
static CRYPTO_ONCE tn_bio_once=CRYPTO_ONCE_STATIC_INIT;
static BIO_METHOD *tn_bio_method;
static void tn_bio_init(void) {
    tn_bio_method=BIO_meth_new(BIO_TYPE_SOURCE_SINK|BIO_get_new_index(),"TypedNative bounded TLS records");
    if(tn_bio_method && !(BIO_meth_set_create(tn_bio_method,tn_bio_create) && BIO_meth_set_destroy(tn_bio_method,tn_bio_destroy) &&
       BIO_meth_set_read(tn_bio_method,tn_bio_read) && BIO_meth_set_write(tn_bio_method,tn_bio_write) && BIO_meth_set_ctrl(tn_bio_method,tn_bio_ctrl))) {
        BIO_meth_free(tn_bio_method); tn_bio_method=NULL;
    }
}
/* Findings are accumulated without clearing provider errors. The observation
 * callback may continue X509's analysis, but this outer callback rejects ANY
 * finding: an invalid chain can never become an authenticated SSL stream. */
#ifdef TN_TLS_TESTING
static void (*tn_verify_observer)(tn_context *,X509_STORE_CTX *);
#endif
static int tn_verification_class(int error) {
    switch(error) {
    case X509_V_OK: return 0;
    case X509_V_ERR_CERT_REVOKED: return 32;
    case X509_V_ERR_UNABLE_TO_GET_CRL:
    case X509_V_ERR_UNABLE_TO_GET_CRL_ISSUER:
    case X509_V_ERR_UNABLE_TO_DECRYPT_CRL_SIGNATURE:
    case X509_V_ERR_CRL_SIGNATURE_FAILURE:
    case X509_V_ERR_CRL_NOT_YET_VALID:
    case X509_V_ERR_CRL_HAS_EXPIRED:
    case X509_V_ERR_ERROR_IN_CRL_LAST_UPDATE_FIELD:
    case X509_V_ERR_ERROR_IN_CRL_NEXT_UPDATE_FIELD:
    case X509_V_ERR_KEYUSAGE_NO_CRL_SIGN:
    case X509_V_ERR_UNHANDLED_CRITICAL_CRL_EXTENSION:
    case X509_V_ERR_DIFFERENT_CRL_SCOPE:
    case X509_V_ERR_CRL_PATH_VALIDATION_ERROR: return 64;
    case X509_V_ERR_CERT_HAS_EXPIRED: return 4;
    case X509_V_ERR_CERT_NOT_YET_VALID: return 8;
    case X509_V_ERR_HOSTNAME_MISMATCH:
    case X509_V_ERR_IP_ADDRESS_MISMATCH: return 16;
    case X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT:
    case X509_V_ERR_UNABLE_TO_GET_ISSUER_CERT_LOCALLY:
    case X509_V_ERR_UNABLE_TO_VERIFY_LEAF_SIGNATURE:
    case X509_V_ERR_DEPTH_ZERO_SELF_SIGNED_CERT:
    case X509_V_ERR_SELF_SIGNED_CERT_IN_CHAIN:
    case X509_V_ERR_CERT_UNTRUSTED: return 2;
    default: return 1;
    }
}
static int tn_findings_error(unsigned findings) {
    if(findings&1) return -5;
    if(findings&2) return -6;
    if(findings&4) return -8;
    if(findings&8) return -9;
    if(findings&16) return -7;
    if(findings&64) return -19;
    if(findings&32) return -18;
    return 0;
}
static int tn_collect_verification(int good,X509_STORE_CTX *store) {
    SSL *ssl=X509_STORE_CTX_get_ex_data(store,SSL_get_ex_data_X509_STORE_CTX_idx());
    tn_context *c=ssl ? SSL_get_app_data(ssl) : NULL;
    if(!c || tn_budget_check(c)) return 0;
    if(!good) {
        int error=X509_STORE_CTX_get_error(store);
        if(error==X509_V_ERR_OUT_OF_MEM) { (void)tn_provider_failure(-15,-15,-14); c->fatal=-15; return 0; }
        c->findings|=(unsigned)tn_verification_class(error);
    }
#ifdef TN_TLS_TESTING
    if(tn_verify_observer) tn_verify_observer(c,store);
#endif
    return tn_budget_check(c)==0;
}
static unsigned char tn_lower(unsigned char c) { return c>='A' && c<='Z' ? (unsigned char)(c+32) : c; }
static int tn_name_equal(const unsigned char *a,size_t an,const char *b,size_t bn) {
    if(an!=bn) return 0;
    for(size_t i=0;i<an;i++) if(tn_lower(a[i])!=(unsigned char)b[i]) return 0;
    return 1;
}
static int tn_san_matches(X509 *cert,const char *name) {
    GENERAL_NAMES *names=X509_get_ext_d2i(cert,NID_subject_alt_name,NULL,NULL);
    if(!names) return 0;
    int good=0; size_t length=strlen(name);
    for(int i=0;i<sk_GENERAL_NAME_num(names);i++) {
        const GENERAL_NAME *entry=sk_GENERAL_NAME_value(names,i);
        if(entry->type!=GEN_DNS) continue;
        int size=ASN1_STRING_length(entry->d.dNSName);
        if(size<=0) continue;
        const unsigned char *p=ASN1_STRING_get0_data(entry->d.dNSName); size_t n=(size_t)size;
        char normalized[254];
        if(n>2 && p[0]=='*' && p[1]=='.') {
            if(!tn_dns(normalized,p+2,n-2)) continue;
            const char *dot=strchr(name,'.');
            if(dot && dot!=name && tn_name_equal(p+2,n-2,dot+1,length-(size_t)(dot+1-name))) { good=1; break; }
        } else if(tn_dns(normalized,p,n) && tn_name_equal(p,n,name,length)) { good=1; break; }
    }
    GENERAL_NAMES_free(names); return good;
}
static int tn_verify_certificate(X509_STORE_CTX *store,void *arg) {
    (void)arg;
    SSL *ssl=X509_STORE_CTX_get_ex_data(store,SSL_get_ex_data_X509_STORE_CTX_idx());
    tn_context *c=ssl ? SSL_get_app_data(ssl) : NULL;
    if(!c || tn_budget_check(c)) return 0;
    /* Set explicit time BEFORE X509_verify_cert builds/selects the path. */
    X509_VERIFY_PARAM *param=X509_STORE_CTX_get0_param(store);
    X509_VERIFY_PARAM_set_time(param,(time_t)c->verification_seconds);
    if(!(X509_VERIFY_PARAM_get_flags(param)&X509_V_FLAG_USE_CHECK_TIME)) { c->fatal=-17; return 0; }
    X509_VERIFY_PARAM_set_depth(param,16);
    X509_VERIFY_PARAM_set_hostflags(param,X509_CHECK_FLAG_NEVER_CHECK_SUBJECT|X509_CHECK_FLAG_NO_PARTIAL_WILDCARDS);
    int server=c->config->material->base.kind==2;
    if(!X509_VERIFY_PARAM_set_purpose(param,server ? X509_PURPOSE_SSL_CLIENT : X509_PURPOSE_SSL_SERVER)) { c->fatal=-17; return 0; }
    const tn_material *roots=server
        ? (c->route ? c->route->roots : c->config->peer_material) : c->config->material;
    if(roots && roots->crls &&
       !X509_VERIFY_PARAM_set_flags(param,X509_V_FLAG_CRL_CHECK|X509_V_FLAG_CRL_CHECK_ALL)) {
        c->fatal=tn_provider_failure(-17,-15,-14);
        return 0;
    }
    X509 *leaf=X509_STORE_CTX_get0_cert(store);
    STACK_OF(X509) *untrusted=X509_STORE_CTX_get0_untrusted(store);
    if(!leaf) c->findings|=1;
    if(!server && leaf && !(c->config->ip_len
        ? X509_check_ip(leaf,c->config->ip,c->config->ip_len,0)==1
        : tn_san_matches(leaf,c->config->name))) {
        int r=tn_provider_failure(-7,-15,-14);
        if(r!=-7) { c->fatal=r; return 0; }
        c->findings|=16;
    }
    /* Bound public keys before any expensive path signature verification. */
    if(leaf && !tn_cert_profile(leaf)) {
        int r=tn_provider_failure(-5,-15,-14);
        if(r!=-5) { c->fatal=r; return 0; }
        c->findings|=1;
    }
    int count=untrusted ? sk_X509_num(untrusted) : 0;
    if(count>16) { c->fatal=-15; return 0; }
    for(int i=0;i<count;i++) if(!tn_cert_profile(sk_X509_value(untrusted,i))) {
        int r=tn_provider_failure(-5,-15,-14);
        if(r!=-5) { c->fatal=r; return 0; }
        c->findings|=1;
    }
    if(c->findings&1) { c->verify_error=-5; return 0; }
    if(tn_budget_check(c)) return 0;
    X509_STORE_CTX_set_verify_cb(store,tn_collect_verification);
#ifdef TN_TLS_TESTING
    c->budget_verify_runs++;
#endif
    int verified=X509_verify_cert(store);
    if(tn_budget_check(c)) return 0;
    if(verified<0 && !c->fatal) c->fatal=tn_provider_failure(X509_STORE_CTX_get_error(store)==X509_V_ERR_OUT_OF_MEM ? -15 : -17,-15,-14);
    if(verified==0 && !c->findings && !c->fatal) c->findings|=(unsigned)tn_verification_class(X509_STORE_CTX_get_error(store));
    if(verified==1 && roots && roots->disallowed) {
        STACK_OF(X509) *chain=X509_STORE_CTX_get0_chain(store);
        for(int i=0;i<sk_X509_num(chain);i++) {
            X509 *entry=sk_X509_value(chain,i);
            if(sk_X509_find(roots->disallowed,entry)>=0) c->findings|=1;
            if(tn_budget_check(c)) return 0;
        }
    }
    c->verify_error=tn_findings_error(c->findings);
    return verified==1 && !c->fatal && !c->verify_error;
}
static int tn_sni_callback(SSL *ssl,int *alert,void *arg) {
    (void)arg;
    tn_context *c=SSL_get_app_data(ssl); const char *sni=SSL_get_servername(ssl,TLSEXT_NAMETYPE_host_name);
    if(!sni || c->config->routes) return SSL_TLSEXT_ERR_OK;
    char normalized[254]; size_t n=strlen(sni);
    if(!tn_dns(normalized,(const unsigned char *)sni,n) || !tn_san_matches(sk_X509_value(c->config->material->chain,0),normalized)) {
        c->fatal=tn_provider_failure(-10,-15,-14); *alert=SSL_AD_UNRECOGNIZED_NAME; return SSL_TLSEXT_ERR_ALERT_FATAL;
    }
    return SSL_TLSEXT_ERR_OK;
}
static int tn_alpn_select(SSL *ssl,const unsigned char **out,unsigned char *outlen,const unsigned char *offered,unsigned offered_len,void *arg) {
    (void)arg;
    tn_context *c=SSL_get_app_data(ssl);
    for(size_t at=0;at<c->config->alpn_len;) {
        size_t len=c->config->alpn[at++]; const unsigned char *want=c->config->alpn+at; at+=len;
        for(size_t peer=0;peer<offered_len;) {
            size_t n=offered[peer++];
            if(!n || n>offered_len-peer) { c->fatal=-12; return SSL_TLSEXT_ERR_ALERT_FATAL; }
            if(n==len && !memcmp(want,offered+peer,n)) { *out=want; *outlen=(unsigned char)n; return SSL_TLSEXT_ERR_OK; }
            peer+=n;
        }
    }
    if(c->config->alpn_len) { c->fatal=-11; return SSL_TLSEXT_ERR_ALERT_FATAL; }
    return SSL_TLSEXT_ERR_NOACK;
}
extern void tn_gc_blocking_call(void (*fn)(void *),void *arg);
typedef struct tn_material_call {
    int pem,kind; unsigned char *chain,*key; size_t chain_len,key_len; int64_t result;
} tn_material_call;
static void tn_material_worker(void *arg) {
    tn_material_call *a=arg;
    a->result=tn_material_impl(a->pem,a->kind,a->chain,a->chain_len,a->key,a->key_len);
}
int64_t tn_tls_trust_new(int64_t pem,uintptr_t bytes,uintptr_t length) {
    if(pem!=0 && pem!=1) return -1;
    int r=tn_chain_preflight((int)pem,(const unsigned char *)bytes,length,256,16777216);
    if(r) return r;
    unsigned char *copy=malloc(length); if(!copy) return -6;
    memcpy(copy,(const void *)bytes,length);
    tn_material_call a={(int)pem,1,copy,NULL,length,0,0};
    tn_gc_blocking_call(tn_material_worker,&a); free(copy); return a.result;
}
int64_t tn_tls_identity_new(int64_t pem,uintptr_t chain,uintptr_t chain_len,uintptr_t key,uintptr_t key_len) {
    if((pem!=0 && pem!=1) || !key || !key_len) return -1;
    if(key_len>65536) return -6;
    int r=tn_chain_preflight((int)pem,(const unsigned char *)chain,chain_len,16,1048576);
    if(r) return r;
    unsigned char *cc=malloc(chain_len),*kc=malloc(key_len);
    if(!cc || !kc) { free(cc); free(kc); return -6; }
    memcpy(cc,(const void *)chain,chain_len); memcpy(kc,(const void *)key,key_len);
    tn_material_call a={(int)pem,2,cc,kc,chain_len,key_len,0};
    tn_gc_blocking_call(tn_material_worker,&a);
    tn_wipe(kc,key_len); free(kc); free(cc); return a.result;
}

static int tn_crl_profile(X509_CRL *crl,size_t *entry_budget) {
    const ASN1_TIME *first=X509_CRL_get0_lastUpdate(crl), *last=X509_CRL_get0_nextUpdate(crl);
    if(!first || !last || ASN1_TIME_compare(first,last)!=-1) return -2;
    if(X509_CRL_get_ext_by_NID(crl,NID_delta_crl,-1)>=0 ||
       X509_CRL_get_ext_by_NID(crl,NID_issuing_distribution_point,-1)>=0) return -5;
    int digest=0,key=0;
    if(!OBJ_find_sigid_algs(X509_CRL_get_signature_nid(crl),&digest,&key) ||
       (digest!=NID_sha256 && digest!=NID_sha384) ||
       (key!=NID_rsaEncryption && key!=NID_X9_62_id_ecPublicKey)) return -5;
    STACK_OF(X509_REVOKED) *entries=X509_CRL_get_REVOKED(crl);
    const int count=entries ? sk_X509_REVOKED_num(entries) : 0;
    if((size_t)count>*entry_budget) return -6;
    *entry_budget-=(size_t)count;
    for(int i=0;i<count;i++) {
        const X509_REVOKED *item=sk_X509_REVOKED_value(entries,i);
        if(X509_REVOKED_get_ext_by_NID(item,NID_certificate_issuer,-1)>=0) return -5;
        if(X509_REVOKED_get_ext_by_NID(item,NID_crl_reason,-1)<0) continue;
        ERR_clear_error();
        ASN1_ENUMERATED *reason=X509_REVOKED_get_ext_d2i(item,NID_crl_reason,NULL,NULL);
        if(!reason) return tn_provider_failure(-2,-6,-7);
        const long code=ASN1_ENUMERATED_get(reason);
        ASN1_ENUMERATED_free(reason);
        if(code==CRL_REASON_REMOVE_FROM_CRL) return -5;
    }
    return 0;
}

/* As with other DER vectors, the caller has checked all block boundaries. */
static int tn_load_crls(tn_material *material,const unsigned char *input,size_t length) {
    size_t remaining=TN_CRL_ENTRIES;
    for(size_t at=0;at<length;) {
        const size_t size=((size_t)input[at]<<24)|((size_t)input[at+1]<<16)|
                          ((size_t)input[at+2]<<8)|input[at+3];
        at+=4;
        const unsigned char *cursor=input+at;
        ERR_clear_error();
        X509_CRL *crl=d2i_X509_CRL(NULL,&cursor,(long)size);
        if(!crl || cursor!=input+at+size) {
            X509_CRL_free(crl);
            return tn_provider_failure(-2,-6,-7);
        }
        int error=tn_crl_profile(crl,&remaining);
        for(int i=0;!error && i<sk_X509_CRL_num(material->crls);i++) {
            X509_CRL *other=sk_X509_CRL_value(material->crls,i);
            if(!X509_NAME_cmp(X509_CRL_get_issuer(crl),X509_CRL_get_issuer(other))) error=-2;
        }
        if(!error && !sk_X509_CRL_push(material->crls,crl)) error=tn_provider_failure(-6,-6,-7);
        if(error) { X509_CRL_free(crl); return error; }
        at+=size;
    }
    return 0;
}

typedef struct tn_crl_call {
    tn_material *material;
    const unsigned char *input;
    size_t length;
    int result;
} tn_crl_call;

static void tn_crl_worker(void *arg) {
    tn_crl_call *call=arg;
    ERR_clear_error();
    call->material->crls=sk_X509_CRL_new_null();
    call->result=call->material->crls ? tn_load_crls(call->material,call->input,call->length)
                                     : tn_provider_failure(-6,-6,-7);
}

int64_t tn_tls_trust_require_crls(int64_t handle,uintptr_t input,size_t length) {
    tn_object *object=tn_obj(handle);
    if(!object || object->kind!=1) return -1;
    int preflight=tn_chain_preflight(0,(const unsigned char *)input,length,TN_CRL_COUNT,TN_CRL_BYTES);
    if(preflight) return preflight;
    unsigned char *copy=malloc(length);
    if(!copy) return -6;
    memcpy(copy,(const void *)input,length);
    tn_material *supplied=(tn_material *)object;
    tn_material *source=supplied->trust_source ? supplied->trust_source : supplied;
    tn_material *material=calloc(1,sizeof *material);
    if(!material || !tn_retain(&source->base)) { free(material); free(copy); return -6; }
    tn_base(&material->base,1);
    material->trust_source=source;
    material->chain=source->chain;
    material->disallowed=source->disallowed;
    tn_crl_call call={material,copy,length,0};
    tn_gc_blocking_call(tn_crl_worker,&call);
    free(copy);
    if(call.result) {
        tn_tls_release(tn_handle(material));
        return call.result;
    }
    return tn_handle(material);
}
