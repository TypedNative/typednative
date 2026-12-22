/* Platform trust is loaded explicitly, once per TrustStore. Included after TLS core. */
enum { TN_ROOTS_COUNT = 4096, TN_ROOTS_BYTES = 16 * 1024 * 1024 };
enum { TN_DENY_SERVER = 1, TN_DENY_CLIENT = 2 };

#if defined(_WIN32) || defined(__linux__) || defined(TN_TLS_TESTING)
static int tn_anchor_restrict(X509 *cert, unsigned denied) {
    if((denied & TN_DENY_SERVER) && !X509_add1_reject_object(cert,OBJ_nid2obj(NID_server_auth)))
        return tn_provider_failure(-6,-6,-7);
    if((denied & TN_DENY_CLIENT) && !X509_add1_reject_object(cert,OBJ_nid2obj(NID_client_auth)))
        return tn_provider_failure(-6,-6,-7);
    return 0;
}

/* Takes ownership of cert regardless of result. Duplicate anchors retain restrictions. */
static int tn_roots_add(tn_material *material, X509 *cert, unsigned denied) {
    ERR_clear_error();
    if(!tn_ca(cert) || !tn_key_profile(X509_get0_pubkey(cert))) {
        X509_free(cert);
        return tn_provider_failure(0,-6,-7);
    }
    for(int i=0;i<sk_X509_num(material->chain);i++) {
        X509 *existing=sk_X509_value(material->chain,i);
        if(X509_cmp(existing,cert)!=0) continue;
        if(X509_get0_trust_objects(cert) || X509_get0_reject_objects(cert)) {
            if(X509_check_trust(cert,X509_TRUST_SSL_SERVER,0)!=X509_TRUST_TRUSTED) denied|=TN_DENY_SERVER;
            if(X509_check_trust(cert,X509_TRUST_SSL_CLIENT,0)!=X509_TRUST_TRUSTED) denied|=TN_DENY_CLIENT;
        }
        X509_free(cert);
        return tn_anchor_restrict(existing,denied);
    }
    int error=tn_anchor_restrict(cert,denied);
    if(!error && !sk_X509_push(material->chain,cert)) error=tn_provider_failure(-6,-6,-7);
    if(error) X509_free(cert);
    return error;
}
#endif

#if defined(__linux__) || defined(TN_TLS_TESTING)
static int tn_decode_bundle_entry(const unsigned char *bytes,size_t size,int trusted,X509 **out) {
    ERR_clear_error();
    BIO *bio=BIO_new_mem_buf(bytes,(int)size);
    if(!bio) return tn_provider_failure(-6,-6,-7);
    char *label=NULL,*header=NULL;
    unsigned char *der=NULL;
    long length=0;
    X509 *cert=NULL;
    if(PEM_read_bio(bio,&label,&header,&der,&length) && label && header && !*header && length>0 &&
       !strcmp(label,trusted ? "TRUSTED CERTIFICATE" : "CERTIFICATE")) {
        const unsigned char *cursor=der;
        cert=trusted ? d2i_X509_AUX(NULL,&cursor,length) : d2i_X509(NULL,&cursor,length);
        if(cert && cursor!=der+length) { X509_free(cert); cert=NULL; }
    }
    const int error=cert ? 0 : tn_provider_failure(-2,-6,-7);
    OPENSSL_free(label); OPENSSL_free(header); OPENSSL_free(der); BIO_free(bio);
    *out=cert;
    return error;
}

static int tn_roots_parse_bundle(tn_material *material,const unsigned char *bytes,size_t size) {
    static const char begin[]="-----BEGIN CERTIFICATE-----";
    static const char end[]="-----END CERTIFICATE-----";
    static const char begin_aux[]="-----BEGIN TRUSTED CERTIFICATE-----";
    static const char end_aux[]="-----END TRUSTED CERTIFICATE-----";
    size_t at=0, count=0;
    while(at<size) {
        if(tn_space(bytes[at])) { ++at; continue; }
        if(bytes[at]=='#') { while(at<size && bytes[at]!='\n') ++at; continue; }
        const char *ending=end;
        int trusted=0;
        size_t start_size=sizeof begin-1, end_size=sizeof end-1;
        if(size-at>=sizeof begin_aux-1 && !memcmp(bytes+at,begin_aux,sizeof begin_aux-1)) {
            start_size=sizeof begin_aux-1;
            end_size=sizeof end_aux-1;
            ending=end_aux;
            trusted=1;
        } else if(size-at<start_size || memcmp(bytes+at,begin,start_size)) return -2;
        size_t stop=at+start_size;
        while(size-stop>=end_size && memcmp(bytes+stop,ending,end_size)) ++stop;
        if(size-stop<end_size) return -2;
        stop+=end_size;
        if(stop-at>TN_CERT_MAX || ++count>TN_ROOTS_COUNT) return -6;
        X509 *cert=NULL;
        int error=tn_decode_bundle_entry(bytes+at,stop-at,trusted,&cert);
        if(error) return error;
        error=tn_roots_add(material,cert,0);
        if(error) return error;
        at=stop;
    }
    return 0;
}
#endif

#ifdef _WIN32
#include <wincrypt.h>

static int tn_platform_roots_error(DWORD error) {
    if(error==ERROR_OUTOFMEMORY || error==ERROR_NOT_ENOUGH_MEMORY) return -6;
    tn_code=(int64_t)(int32_t)error;
    return -8;
}

static int tn_disallowed_order(const X509 *const *left,const X509 *const *right) {
    return X509_cmp(*left,*right);
}

static int tn_windows_root_usage(PCCERT_CONTEXT cert,unsigned *denied) {
    DWORD size=0;
    if(!CertGetEnhancedKeyUsage(cert,0,NULL,&size)) return tn_platform_roots_error(GetLastError());
    if(size<sizeof(CERT_ENHKEY_USAGE) || size>TN_CERT_MAX) return -6;
    PCERT_ENHKEY_USAGE usage=malloc(size);
    if(!usage) return -6;
    SetLastError(ERROR_SUCCESS);
    const BOOL loaded=CertGetEnhancedKeyUsage(cert,0,usage,&size);
    const DWORD last=GetLastError();
    if(!loaded) { free(usage); return tn_platform_roots_error(last); }
    if(!usage->cUsageIdentifier && last==(DWORD)CRYPT_E_NOT_FOUND) {
        *denied=0;
    } else {
        *denied=TN_DENY_SERVER|TN_DENY_CLIENT;
        for(DWORD i=0;i<usage->cUsageIdentifier;i++) {
            const char *oid=usage->rgpszUsageIdentifier[i];
            if(!strcmp(oid,szOID_ANY_ENHANCED_KEY_USAGE)) *denied=0;
            if(!strcmp(oid,szOID_PKIX_KP_SERVER_AUTH)) *denied&=~TN_DENY_SERVER;
            if(!strcmp(oid,szOID_PKIX_KP_CLIENT_AUTH)) *denied&=~TN_DENY_CLIENT;
        }
    }
    free(usage);
    return 0;
}

static int tn_windows_capture_store(tn_material *material,HCERTSTORE store,int disallowed,size_t *remaining) {
    PCCERT_CONTEXT item=NULL;
    int error=0;
    size_t seen=0;
    while((item=CertEnumCertificatesInStore(store,item))!=NULL) {
        const size_t length=item->cbCertEncoded;
        if(++seen>TN_ROOTS_COUNT || length>TN_CERT_MAX || length>*remaining) { error=-6; break; }
        *remaining-=length;
        ERR_clear_error();
        const unsigned char *cursor=item->pbCertEncoded;
        X509 *cert=d2i_X509(NULL,&cursor,(long)length);
        if(!cert || cursor!=item->pbCertEncoded+length) {
            X509_free(cert); error=tn_provider_failure(-2,-6,-7); break;
        }
        if(disallowed) {
            if(sk_X509_num(material->disallowed)>=TN_ROOTS_COUNT || !sk_X509_push(material->disallowed,cert)) {
                X509_free(cert); error=tn_provider_failure(-6,-6,-7); break;
            }
        } else {
            unsigned denied=0;
            error=tn_windows_root_usage(item,&denied);
            if(error) { X509_free(cert); break; }
            error=tn_roots_add(material,cert,denied);
            if(error) break;
        }
    }
    if(item) {
        CertFreeCertificateContext(item);
    } else {
        DWORD last=GetLastError();
        if(last!=(DWORD)CRYPT_E_NOT_FOUND && last!=ERROR_NO_MORE_FILES) error=tn_platform_roots_error(last);
    }
    return error;
}

static int tn_windows_read_store(tn_material *material,DWORD location,const wchar_t *name,
                                 int disallowed,size_t *remaining) {
    HCERTSTORE store=CertOpenStore(CERT_STORE_PROV_SYSTEM_W,0,0,
        location|CERT_STORE_READONLY_FLAG|CERT_STORE_OPEN_EXISTING_FLAG,name);
    if(!store) {
        DWORD last=GetLastError();
        if(last==(DWORD)CRYPT_E_NOT_FOUND || last==ERROR_FILE_NOT_FOUND) return disallowed ? 0 : -5;
        return tn_platform_roots_error(last);
    }
    const int error=tn_windows_capture_store(material,store,disallowed,remaining);
    CertCloseStore(store,0);
    return error;
}

static int tn_read_system_roots(tn_material *material) {
    size_t remaining=TN_ROOTS_BYTES;
    material->disallowed=sk_X509_new(tn_disallowed_order);
    if(!material->disallowed) return tn_provider_failure(-6,-6,-7);
    int error=tn_windows_read_store(material,CERT_SYSTEM_STORE_CURRENT_USER,L"ROOT",0,&remaining);
    if(!error) error=tn_windows_read_store(material,CERT_SYSTEM_STORE_CURRENT_USER,L"Disallowed",1,&remaining);
    if(!error) error=tn_windows_read_store(material,CERT_SYSTEM_STORE_LOCAL_MACHINE,L"Disallowed",1,&remaining);
    if(!error) sk_X509_sort(material->disallowed);
    return error;
}

#elif defined(__linux__)
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

static int tn_linux_read_bundle(tn_material *material,int fd) {
    struct stat info;
    if(fstat(fd,&info)<0) { tn_code=errno; return -8; }
    if(!S_ISREG(info.st_mode) || info.st_size<=0) return -2;
    if(info.st_size>TN_ROOTS_BYTES) return -6;
    const size_t size=(size_t)info.st_size;
    unsigned char *bytes=malloc(size+1);
    if(!bytes) return -6;
    int error=0;
    size_t at=0;
    while(at<=size) {
        ssize_t got=read(fd,bytes+at,size+1-at);
        if(got>0) { at+=(size_t)got; continue; }
        if(got==0) break;
        if(errno==EINTR) continue;
        tn_code=errno;
        error=-8;
        break;
    }
    if(!error) error=at==size ? tn_roots_parse_bundle(material,bytes,size) : -2;
    free(bytes);
    return error;
}

static int tn_read_system_roots(tn_material *material) {
    static const char *const paths[]={
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/pki/tls/certs/ca-bundle.crt",
        "/etc/ssl/ca-bundle.pem",
        "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
        "/etc/ssl/cert.pem",
    };
    for(size_t i=0;i<sizeof paths/sizeof *paths;i++) {
        int flags=O_RDONLY|O_NONBLOCK|O_NOCTTY;
#ifdef O_CLOEXEC
        flags|=O_CLOEXEC;
#endif
        int fd=open(paths[i],flags);
        if(fd<0) {
            if(errno==ENOENT || errno==ENOTDIR) continue;
            tn_code=errno;
            return -8;
        }
#ifndef O_CLOEXEC
        if(fcntl(fd,F_SETFD,FD_CLOEXEC)<0) { tn_code=errno; close(fd); return -8; }
#endif
        const int error=tn_linux_read_bundle(material,fd);
        close(fd);
        return error;
    }
    return -5;
}
#else
static int tn_read_system_roots(tn_material *material) {
    (void)material;
    return -5;
}
#endif

static int tn_usable_system_roots(tn_material *material) {
    for(int i=0;i<sk_X509_num(material->chain);i++) {
        X509 *anchor=sk_X509_value(material->chain,i);
        if(material->disallowed && sk_X509_find(material->disallowed,anchor)>=0) continue;
        if(X509_check_trust(anchor,X509_TRUST_SSL_SERVER,0)==X509_TRUST_TRUSTED ||
           X509_check_trust(anchor,X509_TRUST_SSL_CLIENT,0)==X509_TRUST_TRUSTED) return 1;
    }
    return 0;
}

static void tn_system_roots_worker(void *out) {
    int64_t *result=out;
    tn_code=0;
    ERR_clear_error();
    tn_material *material=calloc(1,sizeof *material);
    if(!material) { *result=-6; return; }
    tn_base(&material->base,1);
    material->chain=sk_X509_new_null();
    int error=material->chain ? tn_read_system_roots(material) : tn_provider_failure(-6,-6,-7);
    if(!error && !tn_usable_system_roots(material)) error=tn_provider_failure(-5,-6,-7);
    if(error) {
        tn_tls_release(tn_handle(material));
        *result=error;
    } else {
        *result=tn_handle(material);
    }
}

int64_t tn_tls_trust_system(void) {
    int64_t result=0;
    tn_gc_blocking_call(tn_system_roots_worker,&result);
    return result;
}
