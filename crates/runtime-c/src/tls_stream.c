/* Concatenated after tls.c: native context lifecycle and one bounded pump step. */
static int tn_stop(tn_context *c,int error) {
    c->poisoned=1;
    tn_wipe(c->plain,sizeof c->plain); c->plain_begin=c->plain_end=0;
    return error;
}
static int tn_ssl_error(tn_context *c,int result) {
    int error=SSL_get_error(c->ssl,result);
    tn_capture();
    if(c->fatal) return tn_stop(c,c->fatal);
    if(c->verify_error) return tn_stop(c,c->verify_error);
    if(error==SSL_ERROR_WANT_READ) {
        if(c->out_end>c->out_begin) return 2;
        return c->record_stop ? 3 : 1;
    }
    if(error==SSL_ERROR_WANT_WRITE) return 2;
    if(error==SSL_ERROR_ZERO_RETURN) {
        if(!c->established || c->operation!=2) return tn_stop(c,-12);
        c->peer_closed=1; return 0;
    }
    unsigned long code=ERR_peek_last_error(); int reason=ERR_GET_REASON(code);
    if(error==SSL_ERROR_SYSCALL && c->eof) return tn_stop(c,-13);
    if(reason==SSL_R_UNEXPECTED_EOF_WHILE_READING) return tn_stop(c,-13);
    if(reason==SSL_R_TLSV1_UNRECOGNIZED_NAME) return tn_stop(c,-10);
    if(reason==SSL_R_NO_APPLICATION_PROTOCOL || reason==SSL_R_TLSV1_ALERT_NO_APPLICATION_PROTOCOL) return tn_stop(c,-11);
    if(reason==ERR_R_MALLOC_FAILURE) return tn_stop(c,-15);
    if(reason==SSL_R_PEER_DID_NOT_RETURN_A_CERTIFICATE || reason==SSL_R_CERTIFICATE_VERIFY_FAILED) return tn_stop(c,-5);
    return tn_stop(c,tn_provider_failure(-12,-15,-14));
}

static int tn_add_roots(X509_STORE *store,const tn_material *roots) {
    if(!store) return 0;
    for(int i=0;i<sk_X509_num(roots->chain);i++) {
        if(!X509_STORE_add_cert(store,sk_X509_value(roots->chain,i))) {
            if(ERR_GET_REASON(ERR_peek_last_error())!=X509_R_CERT_ALREADY_IN_HASH_TABLE) return 0;
            // Duplicate trust entries are permitted; this is not a verification finding.
            ERR_clear_error();
        }
    }
    for(int i=0;i<sk_X509_CRL_num(roots->crls);i++) {
        if(!X509_STORE_add_crl(store,sk_X509_CRL_value(roots->crls,i))) return 0;
    }
    return 1;
}
static int tn_use_identity(SSL_CTX *ctx,const tn_material *identity) {
    if(!SSL_CTX_use_certificate(ctx,sk_X509_value(identity->chain,0)) ||
       !SSL_CTX_use_PrivateKey(ctx,identity->key) || !SSL_CTX_check_private_key(ctx)) return 0;
    for(int i=1;i<sk_X509_num(identity->chain);i++)
        if(!SSL_CTX_add1_chain_cert(ctx,sk_X509_value(identity->chain,i))) return 0;
    return 1;
}

static int tn_compare_routes(const void *left,const void *right) {
    return strcmp(((const tn_sni_route *)left)->name,((const tn_sni_route *)right)->name);
}

static int tn_prepare_sni_route(tn_sni_route *route,const uintptr_t *words) {
    tn_object *identity=tn_obj((int64_t)words[2]), *roots=tn_obj((int64_t)words[3]);
    if(!identity || identity->kind!=2 || (words[3] && (!roots || roots->kind!=1)))
        return -1;
    if(!tn_dns(route->name,(const unsigned char *)words[0],words[1])) return -1;
    ERR_clear_error();
    tn_material *certificate=(tn_material *)identity;
    if(!tn_san_matches(sk_X509_value(certificate->chain,0),route->name))
        return tn_provider_failure(-1,-6,-7);
    if(!tn_retain(identity)) return -6;
    route->identity=certificate;
    if(roots) {
        if(!tn_retain(roots)) return -6;
        route->roots=(tn_material *)roots;
        route->verify_store=X509_STORE_new();
        if(!tn_add_roots(route->verify_store,route->roots)) return tn_provider_failure(-8,-6,-7);
    }
    route->intermediates=sk_X509_new_null();
    if(!route->intermediates) return tn_provider_failure(-6,-6,-7);
    for(int i=1;i<sk_X509_num(certificate->chain);i++) {
        if(!sk_X509_push(route->intermediates,sk_X509_value(certificate->chain,i)))
            return tn_provider_failure(-6,-6,-7);
    }
    return 0;
}

int64_t tn_tls_server_config_routed(int64_t identity,int64_t seconds,uintptr_t alpn,
    uintptr_t alpn_len,int64_t roots,int64_t resume,uintptr_t address,size_t count) {
    if(!address || !count || count>TN_MAX_SNI_ROUTES) return -1;
    int64_t handle=tn_tls_server_config_options(identity,seconds,alpn,alpn_len,roots,resume);
    if(handle<0) return handle;
    tn_config *config=(tn_config *)tn_obj(handle);
    config->routes=calloc(count,sizeof *config->routes);
    int error=-6;
    if(!config->routes) goto failed;
    config->route_count=count;
    const uintptr_t *routes=(const uintptr_t *)address;
    for(size_t i=0;i<count;i++) {
        tn_sni_route *route=&config->routes[i];
        error=tn_prepare_sni_route(route,routes+i*4);
        if(error) goto failed;
        if(resume && route->roots && route->roots->crls) { error=-1; goto failed; }
    }
    qsort(config->routes,count,sizeof *config->routes,tn_compare_routes);
    for(size_t i=1;i<count;i++) {
        if(!strcmp(config->routes[i-1].name,config->routes[i].name)) {
            error=-1;
            goto failed;
        }
    }
    return handle;
failed:
    tn_tls_release(handle);
    return error;
}

/* A publication owns its context/cache even when the same input is republished. */
static int64_t tn_copy_server_config(int64_t handle) {
    tn_object *base=tn_obj(handle);
    if(!base || base->kind!=3) return -1;
    const tn_config *config=(const tn_config *)base;
    if(config->material->base.kind!=2) return -1;
    const int64_t identity=tn_handle(config->material), roots=tn_handle(config->peer_material);
    const uintptr_t alpn=(uintptr_t)config->alpn;
    const int resume=config->session_lock!=NULL;
    if(!config->routes)
        return tn_tls_server_config_options(identity,config->seconds,alpn,config->alpn_len,roots,resume);
    uintptr_t words[TN_MAX_SNI_ROUTES*4];
    for(size_t i=0;i<config->route_count;i++) {
        const tn_sni_route *route=&config->routes[i];
        words[i*4]=(uintptr_t)route->name;
        words[i*4+1]=strlen(route->name);
        words[i*4+2]=(uintptr_t)route->identity;
        words[i*4+3]=(uintptr_t)route->roots;
    }
    return tn_tls_server_config_routed(identity,config->seconds,alpn,config->alpn_len,
        roots,resume,(uintptr_t)words,config->route_count);
}

int64_t tn_tls_server_slot_new(int64_t handle) {
    int64_t snapshot=tn_copy_server_config(handle);
    if(snapshot<0) return snapshot;
    tn_server_slot *slot=calloc(1,sizeof *slot);
    if(!slot) { tn_tls_release(snapshot); return -6; }
    tn_base(&slot->base,5);
    slot->current=(tn_config *)tn_obj(snapshot);
    slot->lock=CRYPTO_THREAD_lock_new();
    if(!slot->lock) { tn_tls_release(tn_handle(slot)); return -6; }
    return tn_handle(slot);
}

int64_t tn_tls_server_slot_replace(int64_t slot_handle,int64_t handle) {
    tn_object *base=tn_obj(slot_handle);
    if(!base || base->kind!=5) return -1;
    tn_server_slot *slot=(tn_server_slot *)base;
    int64_t snapshot=tn_copy_server_config(handle);
    if(snapshot<0) return snapshot;
    if(!CRYPTO_THREAD_write_lock(slot->lock)) { tn_tls_release(snapshot); return -6; }
    tn_config *old=slot->current;
    slot->current=(tn_config *)tn_obj(snapshot);
    CRYPTO_THREAD_unlock(slot->lock);
    tn_tls_release(tn_handle(old));
    return 0;
}

int64_t tn_tls_server_slot_snapshot(int64_t slot_handle) {
    tn_object *base=tn_obj(slot_handle);
    if(!base || base->kind!=5) return -1;
    tn_server_slot *slot=(tn_server_slot *)base;
    if(!CRYPTO_THREAD_read_lock(slot->lock)) return -6;
    int64_t snapshot=tn_tls_clone(tn_handle(slot->current));
    CRYPTO_THREAD_unlock(slot->lock);
    return snapshot;
}

static int tn_route_client_hello(SSL *ssl,int *alert,void *arg) {
    (void)arg;
    tn_context *c=SSL_get_app_data(ssl);
    int stopped=tn_budget_check(c);
    if(stopped) {
        c->fatal=stopped;
        *alert=SSL_AD_INTERNAL_ERROR;
        return SSL_CLIENT_HELLO_ERROR;
    }
    const unsigned char *extension=NULL;
    size_t length=0;
    const tn_sni_route *route=NULL;
    if(SSL_client_hello_get0_ext(ssl,TLSEXT_TYPE_server_name,&extension,&length)) {
        tn_sni_route key={0};
        if(length<5 || (((size_t)extension[0]<<8)|extension[1])!=length-2 ||
           extension[2]!=TLSEXT_NAMETYPE_host_name ||
           (((size_t)extension[3]<<8)|extension[4])!=length-5 ||
           !tn_dns(key.name,extension+5,length-5)) goto unrecognized;
        route=bsearch(&key,c->config->routes,c->config->route_count,sizeof key,tn_compare_routes);
        if(!route) goto unrecognized;
    }
    if(c->route_selected) {
        // A retry must continue under the same name and authentication policy.
        if(c->route!=route) goto unrecognized;
        return SSL_CLIENT_HELLO_SUCCESS;
    }
    c->route=route;
    c->route_selected=1;
    if(!route) return SSL_CLIENT_HELLO_SUCCESS;

    const tn_material *identity=route->identity;
    // A fallback with another key type must not remain a candidate.
    SSL_certs_clear(ssl);
    const unsigned char scope=(unsigned char)(route-c->config->routes+1);
    if(!SSL_set_session_id_context(ssl,&scope,sizeof scope) ||
       !SSL_use_cert_and_key(ssl,sk_X509_value(identity->chain,0),identity->key,route->intermediates,1) ||
       !SSL_set1_verify_cert_store(ssl,route->verify_store)) {
        c->fatal=tn_provider_failure(-17,-15,-14);
        *alert=SSL_AD_INTERNAL_ERROR;
        return SSL_CLIENT_HELLO_ERROR;
    }
    SSL_set_verify(ssl,route->roots ? SSL_VERIFY_PEER|SSL_VERIFY_FAIL_IF_NO_PEER_CERT : SSL_VERIFY_NONE,NULL);
    return SSL_CLIENT_HELLO_SUCCESS;
unrecognized:
    c->fatal=-10;
    *alert=SSL_AD_UNRECOGNIZED_NAME;
    return SSL_CLIENT_HELLO_ERROR;
}

static int tn_remember_session(SSL *ssl,SSL_SESSION *session) {
    tn_context *c=SSL_get_app_data(ssl);
    if(!c->established || tn_budget_check(c) || !SSL_SESSION_is_resumable(session)) return 0;
    tn_config *config=c->config;
    // Keep our own copy: SSL_free may mark its session non-resumable.
    int marked=ERR_set_mark();
    SSL_SESSION *saved=SSL_SESSION_dup(session);
    if(marked) ERR_pop_to_mark(); else ERR_clear_error();
    if(!saved) return 0;
    if(CRYPTO_THREAD_write_lock(config->session_lock)) {
        SSL_SESSION *old=config->session;
        config->session=saved; saved=old;
        CRYPTO_THREAD_unlock(config->session_lock);
    }
    SSL_SESSION_free(saved);
    return 0;
}

static int tn_configure_context(SSL_CTX *ctx,const tn_config *config) {
    int server=config->material->base.kind==2;
    int resume=config->session_lock!=NULL;
    if(!SSL_CTX_set_min_proto_version(ctx,TLS1_3_VERSION) || !SSL_CTX_set_max_proto_version(ctx,TLS1_3_VERSION) ||
       !SSL_CTX_set_ciphersuites(ctx,"TLS_AES_128_GCM_SHA256") ||
       !SSL_CTX_set1_groups_list(ctx,"P-256:P-384") ||
       !SSL_CTX_set1_sigalgs_list(ctx,"ecdsa_secp256r1_sha256:ecdsa_secp384r1_sha384:rsa_pss_rsae_sha256:rsa_pss_rsae_sha384:rsa_pss_pss_sha256:rsa_pss_pss_sha384:rsa_pkcs1_sha256:rsa_pkcs1_sha384")) return 0;
    SSL_CTX_set_security_level(ctx,2);
    SSL_CTX_set_options(ctx,SSL_OP_NO_TICKET|SSL_OP_NO_RENEGOTIATION|SSL_OP_NO_COMPRESSION);
    SSL_CTX_set_session_cache_mode(ctx,!resume ? SSL_SESS_CACHE_OFF :
        server ? SSL_SESS_CACHE_SERVER : SSL_SESS_CACHE_CLIENT|SSL_SESS_CACHE_NO_INTERNAL_STORE);
    if(resume) {
        SSL_CTX_set_timeout(ctx,300);
        if(server) {
            // TLS 1.3 NO_TICKET uses stateful tickets scoped to this SSL_CTX.
            static const unsigned char scope[]="TypeNative TLS";
            SSL_CTX_sess_set_cache_size(ctx,256);
            if(!SSL_CTX_set_session_id_context(ctx,scope,sizeof scope-1)) return 0;
        } else {
            SSL_CTX_sess_set_new_cb(ctx,tn_remember_session);
        }
    }
    SSL_CTX_set_mode(ctx,SSL_MODE_NO_AUTO_CHAIN);
    if(!SSL_CTX_set_num_tickets(ctx,server && resume ? 1 : 0) || !SSL_CTX_set_max_early_data(ctx,0)) return 0;
    SSL_CTX_set_max_cert_list(ctx,TN_HANDSHAKE_MAX);
    SSL_CTX_set_verify_depth(ctx,16);
    SSL_CTX_set_keylog_callback(ctx,tn_secret);
    const tn_material *roots=server ? config->peer_material : config->material;
    const tn_material *identity=server ? config->material : config->peer_material;
    if(roots) {
        SSL_CTX_set_verify(ctx,SSL_VERIFY_PEER|(server ? SSL_VERIFY_FAIL_IF_NO_PEER_CERT : 0),NULL);
        if(!tn_add_roots(SSL_CTX_get_cert_store(ctx),roots)) return 0;
    }
    if(roots || config->routes) SSL_CTX_set_cert_verify_callback(ctx,tn_verify_certificate,NULL);
    if(identity && !tn_use_identity(ctx,identity)) return 0;
    if(server) {
        if(config->routes) SSL_CTX_set_client_hello_cb(ctx,tn_route_client_hello,NULL);
        if(!SSL_CTX_set_tlsext_servername_callback(ctx,tn_sni_callback)) return 0;
        SSL_CTX_set_alpn_select_cb(ctx,tn_alpn_select,NULL);
    }
    return 1;
}
static SSL_CTX *tn_new_options(const tn_config *config) {
    SSL_CTX *ctx=SSL_CTX_new(TLS_method());
    if(ctx && tn_configure_context(ctx,config)) return ctx;
    SSL_CTX_free(ctx);
    return NULL;
}

static SSL_CTX *tn_options(tn_config *config) {
    if(!config->session_lock || config->material->base.kind==1) return tn_new_options(config);
    if(!CRYPTO_THREAD_write_lock(config->session_lock)) return NULL;
    if(!config->session_context) config->session_context=tn_new_options(config);
    SSL_CTX *ctx=config->session_context;
    if(ctx && !SSL_CTX_up_ref(ctx)) ctx=NULL;
    CRYPTO_THREAD_unlock(config->session_lock);
    return ctx;
}

static int tn_offer_session(tn_context *c) {
    tn_config *config=c->config;
    if(!config->session_lock) return 1;
    if(!CRYPTO_THREAD_write_lock(config->session_lock)) return 0;
    SSL_SESSION *session=config->session;
    config->session=NULL;
    CRYPTO_THREAD_unlock(config->session_lock);
    int ok=!session || SSL_set_session(c->ssl,session);
    SSL_SESSION_free(session);
    return ok;
}

#ifdef TN_TLS_TESTING
static int64_t (*tn_verification_clock_for_test)(void);
#endif
static int64_t tn_system_verification_seconds(void) {
#ifdef TN_TLS_TESTING
    if(tn_verification_clock_for_test) return tn_verification_clock_for_test();
#endif
    return (int64_t)time(NULL);
}

static int64_t tn_context_create(int64_t handle) {
    tn_object *p=tn_obj(handle);
    if(!p || p->kind!=3) return -1;
    if(!tn_retain(p)) return -15;
    tn_context *c=calloc(1,sizeof *c);
    if(!c) { tn_tls_release(handle); return -15; }
    tn_base(&c->base,4); c->config=(tn_config *)p;
    unsigned char entropy=0;
    int error=-17;
    ERR_clear_error();
    c->verification_seconds=c->config->seconds;
    if(c->verification_seconds==TN_TLS_SYSTEM_CLOCK) {
        c->verification_seconds=tn_system_verification_seconds();
        if(tn_time_shape(c->verification_seconds)) goto failed;
    }
    if(!OPENSSL_init_ssl(OPENSSL_INIT_NO_LOAD_CONFIG,NULL)) goto failed;
    if(RAND_priv_bytes(&entropy,1)!=1) { error=-14; goto failed; }
    tn_wipe(&entropy,sizeof entropy);
    if(!CRYPTO_THREAD_run_once(&tn_bio_once,tn_bio_init) || !tn_bio_method) { error=-15; goto failed; }
    c->options=tn_options(c->config);
    if(!c->options) goto failed;
    c->ssl=SSL_new(c->options);
    if(!c->ssl) { error=-15; goto failed; }
    if(!SSL_set_app_data(c->ssl,c)) { error=-15; goto failed; }
    c->io=BIO_new(tn_bio_method);
    if(!c->io) { error=-15; goto failed; }
    BIO_set_data(c->io,c); SSL_set_bio(c->ssl,c->io,c->io);
    X509_VERIFY_PARAM *param=SSL_get0_param(c->ssl);
    X509_VERIFY_PARAM_set_time(param,(time_t)c->verification_seconds);
    if(!(X509_VERIFY_PARAM_get_flags(param)&X509_V_FLAG_USE_CHECK_TIME)) goto failed;
    if(c->config->material->base.kind==1) {
        SSL_set_connect_state(c->ssl);
        if(!tn_offer_session(c)) goto failed;
        X509_VERIFY_PARAM_set_hostflags(param,X509_CHECK_FLAG_NEVER_CHECK_SUBJECT|X509_CHECK_FLAG_NO_PARTIAL_WILDCARDS);
        if(c->config->ip_len) {
            if(!X509_VERIFY_PARAM_set1_ip(param,c->config->ip,c->config->ip_len)) goto failed;
        } else if(!SSL_set1_host(c->ssl,c->config->name) || !SSL_set_tlsext_host_name(c->ssl,c->config->name)) goto failed;
        if(c->config->alpn_len && SSL_set_alpn_protos(c->ssl,c->config->alpn,(unsigned)c->config->alpn_len)!=0) goto failed;
    } else { SSL_set_accept_state(c->ssl); }
    return tn_handle(c);
failed:
    error=tn_provider_failure(error,-15,-14);
    tn_wipe(&entropy,sizeof entropy); tn_tls_release(tn_handle(c)); return error;
}
typedef struct tn_context_call { int64_t config,result; } tn_context_call;
static void tn_context_worker(void *arg) {
    tn_context_call *a=arg; a->result=tn_context_create(a->config);
}
int64_t tn_tls_context_new(int64_t config) {
    tn_context_call call={config,0}; tn_gc_blocking_call(tn_context_worker,&call); return call.result;
}

static int tn_complete(tn_context *c) {
    c->completed=1;
    if(c->out_end>c->out_begin) return 2;
    c->completed=0; c->operation=0; return 0;
}
static int tn_start_operation(tn_context *c,int op) {
    if(!c || c->poisoned) return -2;
    if(c->operation && c->operation!=op) return tn_stop(c,-2);
    if(!c->operation) { c->operation=op; c->result=0; }
    return 0;
}
static int tn_step_operation(tn_context *c,int op) {
    if(c->completed) return tn_complete(c);
    if(c->out_end>c->out_begin) return 2;
    c->record_stop=0; ERR_clear_error();
    if(op==1) {
        if(c->established) return tn_complete(c);
        int r=SSL_do_handshake(c->ssl);
        if(r!=1) return tn_ssl_error(c,r);
        if(c->fatal) return tn_stop(c,c->fatal);
        const unsigned char *selected=NULL; unsigned size=0;
        SSL_get0_alpn_selected(c->ssl,&selected,&size);
        if(c->config->alpn_len && (!selected || !size)) return tn_stop(c,-11);
        c->established=1; return tn_complete(c);
    }
    if(!c->established) return tn_stop(c,-2);
    if(op==2) {
        if(c->peer_closed || !c->read_maximum) return tn_complete(c);
        size_t n=0; int r=SSL_read_ex(c->ssl,c->plain,c->read_maximum,&n);
        if(r!=1) {
            int action=tn_ssl_error(c,r);
            if(!action && c->peer_closed) return tn_complete(c);
            return action;
        }
        c->plain_begin=0; c->plain_end=n; c->result=n; return tn_complete(c);
    }
    if(op==3) {
        size_t n=0; int r=SSL_write_ex(c->ssl,c->plain,c->plain_end,&n);
        if(r!=1) return tn_ssl_error(c,r);
        c->result=n; tn_wipe(c->plain,sizeof c->plain); c->plain_begin=c->plain_end=0;
        return tn_complete(c);
    }
    if(c->shutdown_done) return tn_complete(c);
    int r=SSL_shutdown(c->ssl);
    if(r<0) return tn_ssl_error(c,r);
    if(!(SSL_get_shutdown(c->ssl)&SSL_SENT_SHUTDOWN)) return tn_stop(c,-12);
    c->shutdown_done=1; return tn_complete(c);
}
typedef struct tn_operation_call { tn_context *context; int operation,result; } tn_operation_call;
static void tn_operation_worker(void *arg) {
    tn_operation_call *a=arg;
    int before=tn_budget_check(a->context);
    a->result=before ? tn_stop(a->context,before) : tn_step_operation(a->context,a->operation);
    int after=tn_budget_check(a->context);
    if(a->result>=0 && after) a->result=tn_stop(a->context,after);
    tn_budget_clear(a->context);
}
static int tn_run_operation(tn_context *c,int op) {
    int r=tn_start_operation(c,op); if(r) { tn_budget_clear(c); return r; }
    tn_operation_call call={c,op,0}; tn_gc_blocking_call(tn_operation_worker,&call); return call.result;
}
int64_t tn_tls_session_reused(int64_t context) {
    tn_context *c=tn_ctx(context);
    return c && c->established && SSL_session_reused(c->ssl);
}
int64_t tn_tls_handshake(int64_t context) { return tn_run_operation(tn_ctx(context),1); }
int64_t tn_tls_read(int64_t context,uintptr_t maximum) {
    tn_context *c=tn_ctx(context);
    if(!c || c->poisoned || !c->established) { tn_budget_clear(c); return -2; }
    if(!c->operation) {
        if(c->plain_begin<c->plain_end) { tn_budget_clear(c); return tn_stop(c,-2); }
        c->read_maximum=maximum>TN_PLAIN ? TN_PLAIN : maximum;
    }
    return tn_run_operation(c,2);
}
int64_t tn_tls_write(int64_t context,uintptr_t bytes,uintptr_t length) {
    tn_context *c=tn_ctx(context);
    if(!c || c->poisoned || !c->established || c->write_closed) { tn_budget_clear(c); return -2; }
    if(!c->operation) {
        if((!bytes && length) || c->plain_begin<c->plain_end) { tn_budget_clear(c); return tn_stop(c,-1); }
        size_t n=length>TN_PLAIN ? TN_PLAIN : length;
        if(n) memcpy(c->plain,(const void *)bytes,n);
        c->plain_begin=0; c->plain_end=n;
    }
    return tn_run_operation(c,3);
}
int64_t tn_tls_shutdown(int64_t context) {
    tn_context *c=tn_ctx(context);
    if(!c || c->poisoned || !c->established) { tn_budget_clear(c); return -2; }
    c->write_closed=1; return tn_run_operation(c,4);
}
int64_t tn_tls_result_count(int64_t context) {
    tn_context *c=tn_ctx(context); return !c || c->poisoned ? -2 : (int64_t)c->result;
}
int64_t tn_tls_feed(int64_t context,uintptr_t bytes,uintptr_t length) {
    tn_context *c=tn_ctx(context);
    if(!c || c->poisoned || c->eof) return -2;
    if(!bytes && length) return tn_stop(c,-1);
    size_t n=length; if(n>TN_INPUT-c->in_end) n=TN_INPUT-c->in_end;
    if(n) memcpy(c->input+c->in_end,(const void *)bytes,n);
    c->in_end+=n; return (int64_t)n;
}
void tn_tls_eof(int64_t context) { tn_context *c=tn_ctx(context); if(c) c->eof=1; }
void tn_tls_poison(int64_t context) { tn_context *c=tn_ctx(context); if(c) { tn_budget_clear(c); (void)tn_stop(c,-2); } }
int64_t tn_tls_output_count(int64_t context) {
    // A failed handshake may still own a fatal alert. Trusted cleanup can drain
    // ciphertext while all protocol operations and plaintext access stay poisoned.
    tn_context *c=tn_ctx(context); return !c ? -2 : (int64_t)(c->out_end-c->out_begin);
}
static int64_t tn_copy_bytes(unsigned char *source,size_t *begin,size_t *end,uintptr_t bytes,uintptr_t maximum) {
    if(!bytes && maximum) return -1;
    size_t n=*end-*begin; if(n>maximum) n=maximum;
    if(n) { memcpy((void *)bytes,source+*begin,n); tn_wipe(source+*begin,n); *begin+=n; }
    if(*begin==*end) *begin=*end=0;
    return (int64_t)n;
}
int64_t tn_tls_output_copy(int64_t context,uintptr_t bytes,uintptr_t maximum) {
    tn_context *c=tn_ctx(context); if(!c) return -2;
    return tn_copy_bytes(c->output,&c->out_begin,&c->out_end,bytes,maximum);
}
int64_t tn_tls_read_copy(int64_t context,uintptr_t bytes,uintptr_t maximum) {
    tn_context *c=tn_ctx(context); if(!c || c->poisoned || !c->established) return -2;
    return tn_copy_bytes(c->plain,&c->plain_begin,&c->plain_end,bytes,maximum);
}
int64_t tn_tls_input_idle(int64_t context) {
    const tn_context *c = tn_ctx(context);
    if (!c || !c->established || c->poisoned || c->eof || c->peer_closed || c->write_closed) return 0;
    return c->plain_begin == c->plain_end && c->ready_begin == c->ready_end && !c->in_end &&
        !SSL_has_pending(c->ssl) && BIO_ctrl_pending(SSL_get_rbio(c->ssl)) == 0;
}

int64_t tn_tls_alpn_count(int64_t context) {
    tn_context *c=tn_ctx(context); if(!c || c->poisoned || !c->established) return -2;
    const unsigned char *p=NULL; unsigned n=0; SSL_get0_alpn_selected(c->ssl,&p,&n); return n;
}
int64_t tn_tls_alpn_copy(int64_t context,uintptr_t bytes,uintptr_t maximum) {
    tn_context *c=tn_ctx(context); if(!c || c->poisoned || !c->established) return -2;
    if(!bytes && maximum) return -1;
    const unsigned char *p=NULL; unsigned n=0; SSL_get0_alpn_selected(c->ssl,&p,&n);
    size_t count=n; if(count>maximum) count=maximum;
    if(count) memcpy((void *)bytes,p,count); return (int64_t)count;
}

/* Unlike tn_tls_clone, only the h2 transport handoff may retain a live
 * context. No TLS operation may race the pool's serialized pump. */
int64_t tn_tls_h2_retain(int64_t h) {
    tn_context *c=tn_ctx(h);
    return c && c->established && !c->operation && tn_retain(tn_obj(h)) ? 0 : -1;
}
/* One bounded SSL operation on the memory BIO. WANT_READ on SSL_read
 * leaves no borrowed buffer; allow another stream to write while idle. */
int64_t tn_tls_h2_step(int64_t h, const uint8_t *data, size_t size) {
    tn_context *c=tn_ctx(h);
    if (!c || c->poisoned) return -1;
    int op=data ? 3 : 2;
    if (!c->operation) {
        if (data) {
            if (size>TN_PLAIN) size=TN_PLAIN;
            memcpy(c->plain,data,size);
            c->plain_begin=0; c->plain_end=size;
        } else c->read_maximum=TN_PLAIN;
    }
    if (tn_start_operation(c,op)) return -1;
    int rc=tn_step_operation(c,op);
    if (rc==1 && op==2) c->operation=0;
    return rc;
}
