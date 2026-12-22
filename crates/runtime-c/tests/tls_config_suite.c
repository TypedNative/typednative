
static unsigned config_checks, config_failures;
#define CHECK(expr) do { config_checks++; if(!(expr)) { \
    fprintf(stderr,"FAIL line=%d: %s\n",__LINE__,#expr); config_failures++; } } while(0)
#define PTR(p) ((uintptr_t)(p))

static unsigned char *join(const unsigned char *a,size_t na,const unsigned char *b,size_t nb) {
    unsigned char *p=malloc(na+nb); CHECK(p!=NULL);
    if(!p) exit(2);
    memcpy(p,a,na); memcpy(p+na,b,nb); return p;
}
static unsigned char *vector(const unsigned char *cert,size_t n,size_t count) {
    unsigned char *p=malloc((n+4)*count); CHECK(p!=NULL);
    if(!p) exit(2);
    for(size_t i=0;i<count;i++) {
        unsigned char *at=p+i*(n+4);
        at[0]=(unsigned char)(n>>24); at[1]=(unsigned char)(n>>16);
        at[2]=(unsigned char)(n>>8); at[3]=(unsigned char)n;
        memcpy(at+4,cert,n);
    }
    return p;
}
static void accept_identity(int pem,const unsigned char *cert,size_t n,const unsigned char *key,size_t k) {
    int64_t h=tn_tls_identity_new(pem,PTR(cert),n,PTR(key),k);
    CHECK(h>0); if(h>0) tn_tls_release(h);
    CHECK(config_live==0);
}
static void check_material(void) {
    CHECK(tn_tls_time_check(-1)==-1);
    CHECK(tn_tls_time_check(INT64_C(32535216000))==-1);
    CHECK(tn_tls_time_check(0)==0);
    CHECK(tn_tls_time_check(INT64_C(32535215999))==0);
    CHECK(tn_tls_trust_new(1,0,0)==-1);
    CHECK(tn_tls_trust_new(1,PTR(f_leaf),sizeof f_leaf)==-2);
    CHECK(tn_tls_trust_new(1,PTR("junk"),4)==-2);
    int64_t roots=tn_tls_trust_new(1,PTR(f_root),sizeof f_root);
    CHECK(roots>0);
    if(roots>0) { CHECK(tn_tls_clone(roots)==roots); tn_tls_release(roots); tn_tls_release(roots); }
    int64_t no_ku=tn_tls_trust_new(1,PTR(f_no_ku),sizeof f_no_ku);
    CHECK(no_ku>0); if(no_ku>0) tn_tls_release(no_ku);
    CHECK(tn_tls_trust_new(1,PTR(f_bad_ku),sizeof f_bad_ku)==-2);
    unsigned char *p=join(f_root,sizeof f_root,(const unsigned char *)" \n\t",3);
    roots=tn_tls_trust_new(1,PTR(p),sizeof f_root+3);
    CHECK(roots>0); if(roots>0) tn_tls_release(roots); free(p);
    p=join(f_root,sizeof f_root,(const unsigned char *)"junk",4);
    CHECK(tn_tls_trust_new(1,PTR(p),sizeof f_root+4)==-2); free(p);
    p=vector(f_root_der,sizeof f_root_der,2);
    roots=tn_tls_trust_new(0,PTR(p),2*(sizeof f_root_der+4));
    CHECK(roots>0); if(roots>0) tn_tls_release(roots); free(p);
    accept_identity(1,f_leaf,sizeof f_leaf,f_key,sizeof f_key);
    accept_identity(1,f_leaf,sizeof f_leaf,f_sec1,sizeof f_sec1);
    p=vector(f_leaf_der,sizeof f_leaf_der,1);
    accept_identity(0,p,sizeof f_leaf_der+4,f_ec_der,sizeof f_ec_der);
    accept_identity(0,p,sizeof f_leaf_der+4,f_sec1_der,sizeof f_sec1_der);
    free(p);
    accept_identity(1,f_rsa,sizeof f_rsa,f_pkcs1,sizeof f_pkcs1);
    accept_identity(1,f_rsa,sizeof f_rsa,f_rsa_pkcs8,sizeof f_rsa_pkcs8);
    p=vector(f_rsa_der,sizeof f_rsa_der,1);
    accept_identity(0,p,sizeof f_rsa_der+4,f_pkcs1_der,sizeof f_pkcs1_der);
    accept_identity(0,p,sizeof f_rsa_der+4,f_rsa_pkcs8_der,sizeof f_rsa_pkcs8_der);
    free(p);
    accept_identity(1,f_p384,sizeof f_p384,f_p384_key,sizeof f_p384_key);
    p=vector(f_p384_der,sizeof f_p384_der,1);
    accept_identity(0,p,sizeof f_p384_der+4,f_p384_key_der,sizeof f_p384_key_der);
    free(p);
    CHECK(tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR(f_wrong),sizeof f_wrong)==-4);
    CHECK(tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR(f_zero),sizeof f_zero)==-3);
    CHECK(tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR(f_explicit),sizeof f_explicit)==-5);
    p=vector(f_leaf_der,sizeof f_leaf_der,1);
    CHECK(tn_tls_identity_new(0,PTR(p),sizeof f_leaf_der+4,PTR(f_zero_der),sizeof f_zero_der)==-3);
    CHECK(tn_tls_identity_new(0,PTR(p),sizeof f_leaf_der+4,PTR(f_explicit_der),sizeof f_explicit_der)==-5);
    free(p);
    CHECK(tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,0,0)==-1);
    CHECK(tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR("junk"),4)==-3);
    const unsigned char *unsupported[]={f_encrypted,f_encrypted_old,f_public,f_openssh};
    const size_t lengths[]={sizeof f_encrypted,sizeof f_encrypted_old,sizeof f_public,sizeof f_openssh};
    for(size_t i=0;i<4;i++) CHECK(tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR(unsupported[i]),lengths[i])==-5);
    p=vector(f_leaf_der,sizeof f_leaf_der,1);
    CHECK(tn_tls_identity_new(0,PTR(p),sizeof f_leaf_der+4,PTR(f_encrypted_der),sizeof f_encrypted_der)==-5);
    CHECK(tn_tls_identity_new(0,PTR(p),sizeof f_leaf_der+4,PTR(f_public_der),sizeof f_public_der)==-5);
    unsigned char *bad=join(f_ec_der,sizeof f_ec_der,(const unsigned char *)"!",1);
    CHECK(tn_tls_identity_new(0,PTR(p),sizeof f_leaf_der+4,PTR(bad),sizeof f_ec_der+1)==-3);
    free(bad); free(p);
    p=join(f_key,sizeof f_key,(const unsigned char *)"junk",4);
    CHECK(tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR(p),sizeof f_key+4)==-3); free(p);
    p=join(f_key,sizeof f_key,f_key,sizeof f_key);
    CHECK(tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR(p),2*sizeof f_key)==-3); free(p);
    CHECK(config_live==0);
}
static void check_limits(void) {
    size_t before=crypto_allocations;
    CHECK(tn_tls_trust_new(1,PTR(f_root),16777217)==-6);
    CHECK(tn_tls_identity_new(1,PTR(f_leaf),1048577,PTR(f_key),sizeof f_key)==-6);
    CHECK(tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR(f_key),65537)==-6);
    CHECK(crypto_allocations==before);
    unsigned char *p=vector(f_leaf_der,sizeof f_leaf_der,17);
    CHECK(tn_tls_identity_new(0,PTR(p),17*(sizeof f_leaf_der+4),PTR(f_ec_der),sizeof f_ec_der)==-6);
    free(p);
    p=vector(f_root_der,sizeof f_root_der,257);
    CHECK(tn_tls_trust_new(0,PTR(p),257*(sizeof f_root_der+4))==-6); free(p);
    CHECK(crypto_allocations==before);
    // Complete outer DER objects at the exact encoded-byte limit. They are not
    // certificates, so parsing must reject InvalidCertificate, not ResourceLimit:
    // the bridge's framing bytes do not reduce the public certificate allowance.
    size_t n=262144;
    unsigned char *der=calloc(n,1); CHECK(der!=NULL); if(!der) exit(2);
    der[0]=0x30; der[1]=0x83; der[2]=0x03; der[3]=0xff; der[4]=0xfb;
    p=vector(der,n,4);
    CHECK(tn_tls_identity_new(0,PTR(p),4*(n+4),PTR(f_ec_der),sizeof f_ec_der)==-2); free(p);
    p=vector(der,n,64);
    CHECK(tn_tls_trust_new(0,PTR(p),64*(n+4))==-2); free(p); free(der);
    const unsigned char oversize[]={0,4,0,1};
    CHECK(tn_tls_trust_new(0,PTR(oversize),sizeof oversize)==-6);
    CHECK(config_live==0);
}
static void check_configs(void) {
    int64_t roots=tn_tls_trust_new(1,PTR(f_root),sizeof f_root);
    int64_t identity=tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR(f_key),sizeof f_key);
    CHECK(roots>0 && identity>0); if(roots<0 || identity<0) return;
    const char *bad_names[]={"","localhost.","-bad.test","bad-.test","a..test","127.0.0.1","::1","*.test","localhost:443","https://localhost"};
    for(size_t i=0;i<sizeof bad_names/sizeof bad_names[0];i++)
        CHECK(tn_tls_client_config(roots,PTR(bad_names[i]),strlen(bad_names[i]),1735689600,0,0)==-1);
    const unsigned char h2[]={2,'h','2'},duplicate[]={2,'h','2',2,'h','2'},nul[]={3,'h',0,'2'},empty[]={0};
    CHECK(tn_tls_client_config(roots,PTR("local\0host"),10,1735689600,0,0)==-1);
    CHECK(tn_tls_client_config(roots,PTR("localhost"),9,1735689600,PTR(duplicate),sizeof duplicate)==-1);
    CHECK(tn_tls_server_config(identity,1735689600,PTR(duplicate),sizeof duplicate)==-1);
    CHECK(tn_tls_server_config(identity,1735689600,PTR(nul),sizeof nul)==-1);
    CHECK(tn_tls_server_config(identity,1735689600,PTR(empty),sizeof empty)==-1);
    CHECK(tn_tls_server_config(identity,1735689600,PTR(h2),65536)==-6);
    int64_t client=tn_tls_client_config(roots,PTR("LOCALHOST"),9,1735689600,PTR(h2),sizeof h2);
    int64_t server=tn_tls_server_config(identity,1735689600,PTR(h2),sizeof h2);
    CHECK(client>0 && server>0);
    tn_tls_release(roots); tn_tls_release(identity);
    if(client>0) { CHECK(tn_tls_clone(client)==client); tn_tls_release(client); tn_tls_release(client); }
    if(server>0) { CHECK(tn_tls_clone(server)==server); tn_tls_release(server); tn_tls_release(server); }
    CHECK(config_live==0);
}
static void check_allocation_cleanup(void) {
    for(long stop=0;stop<8;stop++) {
        config_fail_after=stop;
        int64_t roots=tn_tls_trust_new(1,PTR(f_root),sizeof f_root);
        config_fail_after=-1;
        CHECK(roots>0 || roots==-6); if(roots>0) tn_tls_release(roots);
        CHECK(config_live==0);
        config_fail_after=stop;
        int64_t identity=tn_tls_identity_new(1,PTR(f_leaf),sizeof f_leaf,PTR(f_key),sizeof f_key);
        config_fail_after=-1;
        CHECK(identity>0 || identity==-6); if(identity>0) tn_tls_release(identity);
        CHECK(config_live==0);
    }
}
int main(void) {
    CHECK(CRYPTO_set_mem_functions(config_crypto_malloc,config_crypto_realloc,config_crypto_free)==1);
    printf("provider=%s\n",OpenSSL_version(OPENSSL_VERSION));
    check_material(); check_limits(); check_configs(); check_allocation_cleanup();
    printf("checks=%u failures=%u native_allocations=%zu provider_allocations=%zu\n",
        config_checks,config_failures,config_allocations,crypto_allocations);
    return config_failures ? 1 : 0;
}
