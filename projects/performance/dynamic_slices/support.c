#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>
static size_t n,rounds,mode,width,cap;static void *a,*b;static int timing,mutate;
static LARGE_INTEGER frequency;
static size_t setting(const char *name,size_t fallback){const char *s=getenv(name);return s?(size_t)strtoull(s,0,10):fallback;}
size_t db_prepare(size_t kind){
 width=kind;n=setting("DB_N",17);rounds=setting("DB_ROUNDS",10);mode=setting("DB_OVERLAP",0);timing=(int)setting("DB_TIMING",0);mutate=(int)setting("DB_MUTATE",0);
 if(n>262145||rounds>4000000||!rounds||mode>1||(kind!=4&&kind!=8))abort();
 cap=n+2;a=malloc(cap*width);b=malloc(cap*width);if(!a||!b||!QueryPerformanceFrequency(&frequency))abort();
 for(size_t i=0;i<cap;i++){if(width==4){((float*)a)[i]=(float)(i%97)*0.125f+0.25f;((float*)b)[i]=-5.0f-(float)(i%7);}else{((double*)a)[i]=(double)(i%97)*0.125+0.25;((double*)b)[i]=-5.0-(double)(i%7);}}
 return n;
}
size_t db_rounds(void){return rounds;}
uintptr_t db_src(void){return (uintptr_t)a;}
uintptr_t db_dst(void){return mode?(uintptr_t)a+width:(uintptr_t)b;}
size_t db_capacity(void){return cap;}
void db_barrier(void){}
uint64_t db_now(void){if(!timing)return 0;LARGE_INTEGER value;if(!QueryPerformanceCounter(&value))abort();return (uint64_t)(value.QuadPart/frequency.QuadPart)*1000000000ULL+(uint64_t)(value.QuadPart%frequency.QuadPart)*1000000000ULL/(uint64_t)frequency.QuadPart;}
uint64_t db_finish(void){
 void *ra=malloc(cap*width),*rb=malloc(cap*width);if(!ra||!rb)abort();
 for(size_t i=0;i<cap;i++){if(width==4){((float*)ra)[i]=(float)(i%97)*0.125f+0.25f;((float*)rb)[i]=-5.0f-(float)(i%7);}else{((double*)ra)[i]=(double)(i%97)*0.125+0.25;((double*)rb)[i]=-5.0-(double)(i%7);}}
 for(size_t r=0;r<rounds;r++)for(size_t i=0;i<n;i++){if(width==4){float x=((float*)ra)[i]*0.5f;(mode?(float*)ra+1:(float*)rb)[i]=x+0.125f;}else{double x=((double*)ra)[i]*0.5;(mode?(double*)ra+1:(double*)rb)[i]=x+0.125;}}
 if(mutate){if(width==4){((float*)a)[0]+=1.0f;((float*)a)[1]-=1.0f;}else{((double*)a)[0]+=1.0;((double*)a)[1]-=1.0;}}
 for(size_t i=0;i<cap;i++){int ok=width==4?((float*)a)[i]==((float*)ra)[i]&&((float*)b)[i]==((float*)rb)[i]:((double*)a)[i]==((double*)ra)[i]&&((double*)b)[i]==((double*)rb)[i];if(!ok){fprintf(stderr,"field mismatch %llu\n",(unsigned long long)i);exit(75);}}
 free(a);free(b);free(ra);free(rb);return 2*cap;
}
