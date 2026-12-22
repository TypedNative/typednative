#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>
static size_t n,cap,rounds,width,family,overlap,seen;static int timing,mutate;static void *a,*b;static LARGE_INTEGER freq;
static size_t setting(const char*k,size_t d){const char*s=getenv(k);return s?(size_t)strtoull(s,0,10):d;}
static double seed_a(size_t i){return (double)(i%97)*0.125+0.25;}
static double seed_b(size_t i){return -5.0-(double)(i%7);}
size_t gp_prepare(size_t kind){width=kind;n=setting("GP_N",4097);cap=n+2;rounds=setting("GP_ROUNDS",3);family=setting("GP_FAMILY",0);overlap=setting("GP_OVERLAP",0);timing=(int)setting("GP_TIMING",0);mutate=(int)setting("GP_MUTATE",0);seen=0;
 if((kind!=4&&kind!=8)||n>262145||!rounds||rounds>4000000||family>3||overlap>1||(overlap&&family!=0))abort();
 if(!QueryPerformanceFrequency(&freq))abort();a=malloc(cap*width);b=malloc(cap*width);if(!a||!b)abort();for(size_t i=0;i<cap;i++){if(width==4){((float*)a)[i]=(float)seed_a(i);((float*)b)[i]=(float)seed_b(i);}else{((double*)a)[i]=seed_a(i);((double*)b)[i]=seed_b(i);}}return n;}
size_t gp_rounds(void){return rounds;}size_t gp_cap(void){return cap;}size_t gp_mutate(void){return (size_t)mutate;}
uintptr_t gp_src(void){return (uintptr_t)a;}uintptr_t gp_dst(void){return overlap?(uintptr_t)a+width:(uintptr_t)b;}
void gp_barrier(void){}
uint64_t gp_now(void){if(!timing)return 0;LARGE_INTEGER v;if(!QueryPerformanceCounter(&v))abort();return (uint64_t)(v.QuadPart/freq.QuadPart)*1000000000ULL+(uint64_t)(v.QuadPart%freq.QuadPart)*1000000000ULL/(uint64_t)freq.QuadPart;}
float gp_seed_a32(size_t i){return (float)seed_a(i);}float gp_seed_b32(size_t i){return (float)seed_b(i);}
double gp_seed_a64(size_t i){return seed_a(i);}double gp_seed_b64(size_t i){return seed_b(i);}
static void bad(size_t i){fprintf(stderr,"field mismatch %llu\n",(unsigned long long)i);exit(75);}
void gp_audit32(size_t i,float x,float y){float v=(float)seed_a(i);float expected=i<n?v*0.5f+0.125f:(float)seed_b(i);if(i>=cap||x!=v||y!=expected)bad(i);seen++;}
void gp_audit64(size_t i,double x,double y){double v=seed_a(i);double expected=i<n?v*0.5+0.125:seed_b(i);if(i>=cap||x!=v||y!=expected)bad(i);seen++;}
size_t gp_finish_static(void){if(seen!=cap)abort();free(a);free(b);return 2*seen;}
size_t gp_finish(void){void *ra=malloc(cap*width),*rb=malloc(cap*width);if(!ra||!rb)abort();for(size_t i=0;i<cap;i++){if(width==4){((float*)ra)[i]=(float)seed_a(i);((float*)rb)[i]=(float)seed_b(i);}else{((double*)ra)[i]=seed_a(i);((double*)rb)[i]=seed_b(i);}}
 for(size_t r=0;r<rounds;r++)for(size_t i=0;i<n;i++){
  if(width==4){float x=family==1?((float*)rb)[i]:((float*)ra)[i];float t=x*0.5f+0.125f;float y=family==2?(x*0.25f+t)+x*0.25f:t;(overlap?(float*)ra+1:(float*)rb)[i]=y;}
  else{double x=family==1?((double*)rb)[i]:((double*)ra)[i];double t=x*0.5+0.125;double y=family==2?(x*0.25+t)+x*0.25:t;(overlap?(double*)ra+1:(double*)rb)[i]=y;}}
 if(mutate){if(width==4){((float*)a)[0]+=1.0f;((float*)a)[1]-=1.0f;}else{((double*)a)[0]+=1.0;((double*)a)[1]-=1.0;}}
 for(size_t i=0;i<cap;i++){int ok=width==4?((float*)a)[i]==((float*)ra)[i]&&((float*)b)[i]==((float*)rb)[i]:((double*)a)[i]==((double*)ra)[i]&&((double*)b)[i]==((double*)rb)[i];if(!ok)bad(i);}free(a);free(b);free(ra);free(rb);return 2*cap;
}
