
/* All objects here are native-owned. A GC bracket stub is sufficient. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <openssl/ssl.h>
#include <openssl/err.h>
#include <openssl/pem.h>
#include <openssl/x509v3.h>
#include <openssl/core_names.h>
#include <openssl/kdf.h>
#include <openssl/rand.h>
void tn_gc_blocking_call(void (*fn)(void *), void *arg) { fn(arg); }
int64_t tn_cancel_is_set(int64_t token) { (void)token; return 0; }
int64_t tn_clock_monotonic_ns(void) { return 0; }
static size_t config_live, config_allocations, crypto_allocations;
static long config_fail_after = -1;
static int config_fail(void) {
    config_allocations++;
    if(config_fail_after < 0) return 0;
    if(config_fail_after-- == 0) { config_fail_after = -1; return 1; }
    return 0;
}
static void *config_malloc(size_t n) {
    if(config_fail()) return NULL;
    void *p=malloc(n); if(p) config_live++; return p;
}
static void *config_calloc(size_t n,size_t z) {
    if(config_fail()) return NULL;
    void *p=calloc(n,z); if(p) config_live++; return p;
}
static void config_free(void *p) { if(p) config_live--; free(p); }
static void *config_crypto_malloc(size_t n,const char *file,int line) {
    (void)file; (void)line; crypto_allocations++; return malloc(n);
}
static void *config_crypto_realloc(void *p,size_t n,const char *file,int line) {
    (void)file; (void)line; crypto_allocations++; return realloc(p,n);
}
static void config_crypto_free(void *p,const char *file,int line) {
    (void)file; (void)line; free(p);
}
#define malloc config_malloc
#define calloc config_calloc
#define free config_free
