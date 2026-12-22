#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <time.h>
#endif
static uint64_t setting(const char *key, uint64_t fallback) {
    const char *s=getenv(key); if(!s)return fallback;
    char *end; unsigned long long v=strtoull(s,&end,10);
    if(!*s||*end||*s=='-')abort(); return (uint64_t)v;
}
uint64_t or_n(void){uint64_t n=setting("OR_N",17);if(n>4096)abort();return n;}
uint64_t or_rounds(void){uint64_t r=setting("OR_ROUNDS",3);if(!r||r>65536)abort();return r;}
uint64_t or_case(void){uint64_t p=setting("OR_CASE",0);if(p>2)abort();return p;}
uint64_t or_now(void){
    if(!setting("OR_TIMING",0))return 0;
#ifdef _WIN32
    LARGE_INTEGER v,f;if(!QueryPerformanceCounter(&v)||!QueryPerformanceFrequency(&f))abort();
    return (uint64_t)(v.QuadPart/f.QuadPart)*1000000000ULL
        +(uint64_t)(v.QuadPart%f.QuadPart)*1000000000ULL/f.QuadPart;
#else
    struct timespec t;if(clock_gettime(CLOCK_MONOTONIC,&t))abort();
    return (uint64_t)t.tv_sec*1000000000ULL+t.tv_nsec;
#endif
}
/* Separate object, no LTO. Full row audit and metadata are outside timing.
   The optional swapped pair preserves the checksum but must fail the oracle. */
uint64_t or_audit(uint64_t address,uint64_t n,uint64_t frame,uint64_t tag,uint64_t stamp){
    if(tag!=frame*19+7||stamp!=n*23+11){fputs("metadata mismatch\n",stderr);exit(74);}
    uint64_t *p=(uint64_t*)(uintptr_t)address;
    if(n && setting("OR_MUTATE",0)) {uint64_t t=p[0];p[0]=p[1];p[1]=t;}
    uint64_t sum=tag+stamp;
    for(uint64_t i=0;i<n;i++)for(uint64_t j=0;j<4;j++){
        uint64_t want=frame*17+i*13+j*101;
        if(p[4*i+j]!=want){fprintf(stderr,"field mismatch frame=%llu row=%llu field=%llu\n",
            (unsigned long long)frame,(unsigned long long)i,(unsigned long long)j);exit(73);}
        sum+=p[4*i+j];
    }
    return sum;
}
#ifndef OR_OBSERVER
void or_begin(void){}
void or_end(void){}
#endif
