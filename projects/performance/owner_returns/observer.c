/* Isolated generated-LLVM entry hooks. Runtime sources stay unchanged.
   Counts requests, not libc allocations, GC sweeps or physical reclamation. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
enum { OWNER=0, PAYLOAD=1, LIMIT=128 };
typedef struct {uint64_t domain,size,count;} Hist;
static Hist hist[LIMIT];static unsigned used,active;
static uint64_t allocs[2],releases[2],bytes[2];
static void add(uint64_t n,unsigned d){
    if(!active)return;allocs[d]++;bytes[d]+=n;
    unsigned i=0;for(;i<used;i++)if(hist[i].domain==d&&hist[i].size==n)break;
    if(i==used){if(used==LIMIT)abort();hist[used++]=(Hist){d,n,0};}hist[i].count++;
}
extern void *tn_alloc(uint64_t,uint64_t);
extern void *tn_alloc_desc(uint64_t,uint64_t,void*);
extern void tn_dealloc(void*);
extern void *tn_default_alloc(uint64_t,uint64_t);
extern void *tn_default_alloc_atomic(uint64_t,uint64_t);
extern void tn_default_dealloc(void*);
void *or_owner_alloc(uint64_t n,uint64_t a){void*p=tn_alloc(n,a);if(!p)abort();add(n,OWNER);return p;}
void *or_owner_desc(uint64_t n,uint64_t a,void*d){void*p=tn_alloc_desc(n,a,d);if(!p)abort();add(n,OWNER);return p;}
void or_owner_free(void*p){if(active&&p)releases[OWNER]++;tn_dealloc(p);}
void *or_payload_alloc(uint64_t n,uint64_t a){void*p=tn_default_alloc(n,a);if(!p)abort();add(n,PAYLOAD);return p;}
void *or_payload_atomic(uint64_t n,uint64_t a){void*p=tn_default_alloc_atomic(n,a);if(!p)abort();add(n,PAYLOAD);return p;}
void or_payload_free(void*p){if(active&&p)releases[PAYLOAD]++;tn_default_dealloc(p);}
void or_begin(void){active=1;}
void or_end(void){
    active=0;
    for(unsigned d=0;d<2;d++)printf("domain kind=%u allocs=%llu releases=%llu bytes=%llu\n",d,
        (unsigned long long)allocs[d],(unsigned long long)releases[d],(unsigned long long)bytes[d]);
    for(unsigned i=0;i<used;i++)printf("hist kind=%llu size=%llu count=%llu\n",
        (unsigned long long)hist[i].domain,(unsigned long long)hist[i].size,(unsigned long long)hist[i].count);
}
