/* Test-process allocator hooks. Headers must precede malloc macros. */
#include <stdlib.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>
#include <stdio.h>
#include <time.h>
#include <stdatomic.h>
#include <openssl/ssl.h>
#include <openssl/err.h>
#include <openssl/pem.h>
#include <openssl/x509v3.h>
#include <openssl/core_names.h>
#include <openssl/kdf.h>
#include <openssl/rand.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <pthread.h>
#endif

typedef union metrics_header {
    max_align_t alignment;
    struct { size_t size; unsigned domain; } allocation;
} metrics_header;
static size_t metrics_live[2],metrics_peak[2],metrics_blocks[2],metrics_total_peak;
static atomic_flag metrics_lock=ATOMIC_FLAG_INIT;
static int metrics_fail_next;
static void metrics_acquire(void) { while(atomic_flag_test_and_set(&metrics_lock)) {} }
static void metrics_unlock(void) { atomic_flag_clear(&metrics_lock); }
static void *metrics_alloc(size_t n,unsigned domain) {
    if(n>SIZE_MAX-sizeof(metrics_header)) return NULL;
    metrics_acquire();
    if(metrics_fail_next) { metrics_fail_next=0; metrics_unlock(); return NULL; }
    metrics_unlock();
    metrics_header *h=malloc(sizeof *h+n);
    if(!h) return NULL;
    h->allocation.size=n; h->allocation.domain=domain;
    metrics_acquire();
    metrics_live[domain]+=n; metrics_blocks[domain]++;
    if(metrics_live[domain]>metrics_peak[domain]) metrics_peak[domain]=metrics_live[domain];
    size_t total=metrics_live[0]+metrics_live[1];
    if(total>metrics_total_peak) metrics_total_peak=total;
    metrics_unlock();
    return h+1;
}
static void metrics_free(void *p) {
    if(!p) return;
    metrics_header *h=(metrics_header *)p-1;
    metrics_acquire();
    if(h->allocation.domain>1 || !metrics_blocks[h->allocation.domain] ||
       metrics_live[h->allocation.domain]<h->allocation.size) abort();
    metrics_live[h->allocation.domain]-=h->allocation.size;
    metrics_blocks[h->allocation.domain]--;
    metrics_unlock(); free(h);
}
static void *metrics_realloc(void *p,size_t n,unsigned domain) {
    if(!p) return metrics_alloc(n,domain);
    if(!n) { metrics_free(p); return NULL; }
    metrics_header *h=(metrics_header *)p-1;
    void *q=metrics_alloc(n,domain);
    if(q) { memcpy(q,p,n<h->allocation.size ? n : h->allocation.size); metrics_free(p); }
    return q;
}
static void *metrics_malloc(size_t n) { return metrics_alloc(n,0); }
static void *metrics_calloc(size_t n,size_t size) {
    if(size && n>SIZE_MAX/size) return NULL;
    void *p=metrics_alloc(n*size,0); if(p) memset(p,0,n*size); return p;
}
static void *metrics_crypto_malloc(size_t n,const char *file,int line) {
    (void)file; (void)line; return metrics_alloc(n,1);
}
static void *metrics_crypto_realloc(void *p,size_t n,const char *file,int line) {
    (void)file; (void)line; return metrics_realloc(p,n,1);
}
static void metrics_crypto_free(void *p,const char *file,int line) {
    (void)file; (void)line; metrics_free(p);
}
static double metrics_now(void) {
#ifdef _WIN32
    LARGE_INTEGER value,frequency;
    if(!QueryPerformanceCounter(&value) || !QueryPerformanceFrequency(&frequency)) abort();
    return (double)value.QuadPart/(double)frequency.QuadPart;
#else
    struct timespec value;
    if(clock_gettime(CLOCK_MONOTONIC,&value)) abort();
    return (double)value.tv_sec+(double)value.tv_nsec/1e9;
#endif
}
#define malloc metrics_malloc
#define calloc metrics_calloc
#define free metrics_free
