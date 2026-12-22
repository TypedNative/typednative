#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <malloc.h>
#include <windows.h>
static size_t n, rounds, width, fields, visits, pad;
static int family, timing, mutate;
static void *input, *output;
static volatile uint64_t observer;
static LARGE_INTEGER frequency;
static size_t setting(const char *key,size_t fallback) {const char *s=getenv(key);return s?(size_t)strtoull(s,0,10):fallback;}
static void bad(size_t index) {fprintf(stderr,"field mismatch %llu\n",(unsigned long long)index);exit(75);}
static double seed(size_t i) {return 0.25+(double)(i%97)*0.125;}
static double sentinel(size_t i) {return -11.0-(double)(i%17);}
size_t p_prepare(size_t bytes) {
    width=bytes;n=setting("P_N",257);rounds=setting("P_ROUNDS",3);pad=setting("P_PAD",126)*4;
    family=(int)setting("P_FAMILY",0);timing=(int)setting("P_TIMING",0);mutate=(int)setting("P_MUTATE",0);fields=0;visits=0;
    if((width!=4&&width!=8)||n>65537||rounds==0||rounds>4096||family>1||pad>32768||!QueryPerformanceFrequency(&frequency))abort();
    if(!family) {
        input=_aligned_malloc((n+2)*width,64);output=_aligned_malloc((n+2)*16*width,64);if(!input||!output)abort();
        for(size_t i=0;i<n+2;i++) {if(width==4)((float*)input)[i]=(float)seed(i);else((double*)input)[i]=seed(i);}
        for(size_t i=0;i<(n+2)*16;i++) {if(width==4)((float*)output)[i]=(float)sentinel(i);else((double*)output)[i]=sentinel(i);}
    }
    return n;
}
size_t p_rounds(void) {return rounds;}
uintptr_t p_input(void) {return (uintptr_t)input;}
uintptr_t p_output(void) {return (uintptr_t)output;}
void p_barrier(void) {observer++;}
uint64_t p_now(void) {if(!timing)return 0;LARGE_INTEGER q;if(!QueryPerformanceCounter(&q))abort();return (uint64_t)(q.QuadPart/frequency.QuadPart)*1000000000ULL+(uint64_t)(q.QuadPart%frequency.QuadPart)*1000000000ULL/(uint64_t)frequency.QuadPart;}
size_t p_finish(void) {
    if(family) {if(visits!=n*rounds)abort();return fields;}
    if(mutate&&n) {if(width==4){((float*)output)[n*16-1]+=1.0f;((float*)output)[n*16-2]-=1.0f;}else{((double*)output)[n*16-1]+=1.0;((double*)output)[n*16-2]-=1.0;}}
    for(size_t i=0;i<n+2;i++) {
        double x=width==4?((float*)input)[i]:((double*)input)[i];if(x!=seed(i))bad(i);fields++;
        for(size_t j=0;j<16;j++) {
            double actual=width==4?((float*)output)[i*16+j]:((double*)output)[i*16+j];
            double expected=i<n?(seed(i)+(double)(j%4))*0.5+0.125+(double)(j/4):sentinel(i*16+j);
            if(actual!=expected)bad(i*16+j);fields++;
        }
    }
    _aligned_free(input);_aligned_free(output);return fields;
}
size_t p_seed(size_t i) {return 3+i%97;}
void p_owner(uintptr_t address,uintptr_t rows,uintptr_t extra,uint64_t x) {
    const uint64_t *p=(const uint64_t*)address;uintptr_t data;uint64_t len,cap,other_len,other_cap;
    memcpy(&data,(const void*)rows,8);memcpy(&len,(const void*)(rows+8),8);memcpy(&cap,(const void*)(rows+16),8);
    memcpy(&other_len,(const void*)(extra+8),8);memcpy(&other_cap,(const void*)(extra+16),8);
    if(!data||*(const uint64_t*)data!=x||len!=1||cap!=1||other_len!=0||other_cap!=1)bad(visits);
    if(mutate&&visits==0) {((uint64_t*)address)[pad-1]++;((uint64_t*)address)[pad-2]--;}
    if(!timing) {for(size_t i=0;i<pad;i++)if(p[i]!=x+1)bad(i);fields+=pad+5;}
    else {if(p[0]!=x+1||p[pad-1]!=x+1)bad(visits);fields+=7;}
    observer^=p[0]+p[pad-1]+x;visits++;
}
