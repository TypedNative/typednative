/* Isolated diagnostic IR routes only: real pinned runtime remains unchanged.
   Tracks observed allocation entry calls and release requests, not all libc
   allocations, GC sweeps, resident memory or process leaks. Single mutator. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
extern uint64_t ec_current_phase;
enum {OWNER=0,BACKING=1,SLOTS=262144,HISTS=4096};
typedef struct{uintptr_t key;uint64_t size,birth,phase;unsigned domain;} Entry;
typedef struct{uint64_t phase,size,count,bytes;unsigned domain;} Hist;
static Entry entries[SLOTS];static Hist hist[HISTS];static size_t nhist;
static uint64_t event_id,live[2],live_bytes[2],peak[2],peak_bytes[2];
static uint64_t allocs[8][2],releases[8][2],requested[8][2],remaps[8],reuse[8][2];
static uint64_t age_total[2],age_max[2],release_count[2],same_address,moved_address;
static size_t index_of(uintptr_t key){return (size_t)((key>>3)*11400714819323198485ULL)&(SLOTS-1);}
static Entry* lookup(uintptr_t key,int insert){
 size_t idx=index_of(key),free_idx=SLOTS;
 for(size_t k=0;k<SLOTS;k++,idx=(idx+1)&(SLOTS-1)){
  if(entries[idx].key==key)return &entries[idx];
  if(entries[idx].key==1&&free_idx==SLOTS)free_idx=idx;
  if(!entries[idx].key)return insert?&entries[free_idx==SLOTS?idx:free_idx]:0;
 }
 if(insert&&free_idx!=SLOTS)return &entries[free_idx];abort();
}
static void add(void*p,uint64_t size,unsigned domain){
 if(!p)abort();event_id++;unsigned phase=(unsigned)ec_current_phase;
 Entry* e=lookup((uintptr_t)p,1);if(e->key>1)abort();
 /* Address reuse is a reused tombstone slot only when exact address matches
    a bounded last-release ring below; never dereference a freed pointer. */
 *e=(Entry){(uintptr_t)p,size,event_id,phase,domain};
 allocs[phase][domain]++;requested[phase][domain]+=size;
 live[domain]++;live_bytes[domain]+=size;
 if(live[domain]>peak[domain])peak[domain]=live[domain];
 if(live_bytes[domain]>peak_bytes[domain])peak_bytes[domain]=live_bytes[domain];
 size_t h=0;for(;h<nhist;h++)if(hist[h].phase==phase&&hist[h].domain==domain&&hist[h].size==size)break;
 if(h==nhist){if(nhist==HISTS)abort();hist[nhist++]=(Hist){phase,size,0,0,domain};}
 hist[h].count++;hist[h].bytes+=size;
}
static uintptr_t recent[4096];static size_t recent_at;
static void remember_reuse(void*p,unsigned d){
 for(size_t i=0;i<4096;i++)if(recent[i]==(uintptr_t)p){reuse[ec_current_phase][d]++;break;}
}
static void remove_entry(void*p){
 if(!p)return;Entry*e=lookup((uintptr_t)p,0);
 if(!e){fprintf(stderr,"untracked release request\n");abort();}
 unsigned d=e->domain;uint64_t age=++event_id-e->birth;
 releases[ec_current_phase][d]++;age_total[d]+=age;release_count[d]++;
 if(age>age_max[d])age_max[d]=age;
 live[d]--;live_bytes[d]-=e->size;recent[recent_at++%4096]=(uintptr_t)p;e->key=1;
}
extern void*tn_alloc(uint64_t,uint64_t);
extern void*tn_alloc_desc(uint64_t,uint64_t,void*);
extern void tn_dealloc(void*);
extern void*tn_default_alloc(uint64_t,uint64_t);
extern void*tn_default_alloc_atomic(uint64_t,uint64_t);
extern void tn_default_dealloc(void*);
extern void*tn_default_remap(void*,uint64_t,uint64_t,uint64_t);
void*ec_owner_alloc(uint64_t n,uint64_t a){void*p=tn_alloc(n,a);remember_reuse(p,OWNER);add(p,n,OWNER);return p;}
void*ec_owner_desc(uint64_t n,uint64_t a,void*d){void*p=tn_alloc_desc(n,a,d);remember_reuse(p,OWNER);add(p,n,OWNER);return p;}
void ec_owner_free(void*p){remove_entry(p);tn_dealloc(p);}
void*ec_back_alloc(uint64_t n,uint64_t a){void*p=tn_default_alloc(n,a);remember_reuse(p,BACKING);add(p,n,BACKING);return p;}
void*ec_back_atomic(uint64_t n,uint64_t a){void*p=tn_default_alloc_atomic(n,a);remember_reuse(p,BACKING);add(p,n,BACKING);return p;}
void ec_back_free(void*p){remove_entry(p);tn_default_dealloc(p);}
void*ec_back_remap(void*p,uint64_t old,uint64_t n,uint64_t a){
 void*q=tn_default_remap(p,old,n,a);if(!q)return q;
 remaps[ec_current_phase]++;if(q==p)same_address++;else moved_address++;
 remove_entry(p);remember_reuse(q,BACKING);add(q,n,BACKING);return q;
}
void ec_snapshot(void){
 puts("observer_scope=LLVM_entry_routes_not_all_malloc_no_GC_sweeps");
 for(unsigned p=0;p<8;p++)for(unsigned d=0;d<2;d++)
  printf("domain phase=%u kind=%u allocs=%llu releases=%llu requested=%llu reuse_recent4096=%llu\n",p,d,
   (unsigned long long)allocs[p][d],(unsigned long long)releases[p][d],(unsigned long long)requested[p][d],(unsigned long long)reuse[p][d]);
 for(unsigned d=0;d<2;d++)printf("lifetime kind=%u outstanding=%llu outstanding_bytes=%llu peak=%llu peak_bytes=%llu releases=%llu age_events_total=%llu age_events_max=%llu\n",d,
  (unsigned long long)live[d],(unsigned long long)live_bytes[d],(unsigned long long)peak[d],(unsigned long long)peak_bytes[d],
  (unsigned long long)release_count[d],(unsigned long long)age_total[d],(unsigned long long)age_max[d]);
 for(size_t h=0;h<nhist;h++)printf("hist phase=%llu kind=%u size=%llu count=%llu bytes=%llu\n",
  (unsigned long long)hist[h].phase,hist[h].domain,(unsigned long long)hist[h].size,(unsigned long long)hist[h].count,(unsigned long long)hist[h].bytes);
 printf("remap same=%llu moved=%llu\n",(unsigned long long)same_address,(unsigned long long)moved_address);
}
