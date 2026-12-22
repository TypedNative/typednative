#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <assert.h>
#include <limits.h>
_Static_assert(sizeof(float)==4&&sizeof(uint32_t)==4&&sizeof(void*)==8,"x64/f32 fixture");
extern uint64_t perf_now(void);
extern void perf_opaque(void*);
extern void tn_bounds_fail(void);
extern void tn_arith_trap(int);
extern void av_axpy(float*,uint64_t,float*,uint64_t,float*,uint64_t,uint64_t);
extern void av_inplace(float*,uint64_t,uint64_t);
extern void av_offset(float*,uint64_t,uint64_t,uint64_t,uint64_t);
extern void av_checked(uint32_t*,uint64_t,uint32_t*,uint64_t,uint64_t);
extern float av_ordered(float*,uint64_t,uint64_t);
static const void* watched;static size_t watched_len;static int watched_integer;
static uint32_t bits(float x){uint32_t u;memcpy(&u,&x,4);return u;}
static float number(uint32_t u){float x;memcpy(&x,&u,4);return x;}
static uint64_t digest(const void*p,size_t n,int integer){uint64_t h=1469598103934665603ULL;for(size_t i=0;i<n;i++){uint32_t u;memcpy(&u,(const char*)p+4*i,4);if(!integer&&(u&0x7fffffff)>0x7f800000)u=0x7fc00000;h^=u;h*=1099511628211ULL;}return h;}
void av_trap_report(int kind){printf("trap=%d hash=%llu\n",kind,(unsigned long long)digest(watched,watched_len,watched_integer));fflush(stdout);}
__attribute__((noinline,optnone)) static float rounded_add(float a,float b){return a+b;}
__attribute__((noinline,optnone)) static float rounded_mul(float a,float b){return a*b;}
static float input(size_t i){return (float)((i*5)%97)*.125f;}
static int equal(float a,float b){return (isnan(a)&&isnan(b))||bits(a)==bits(b);}

#ifdef AV_REFERENCE
static float load(const float*p,uint64_t len,uint64_t i){if(len>INT64_MAX||i>=len)tn_bounds_fail();return p[i];}
static void store(float*p,uint64_t len,uint64_t i,float v){if(len>INT64_MAX||i>=len)tn_bounds_fail();p[i]=v;}
void av_axpy(float*a,uint64_t al,float*b,uint64_t bl,float*d,uint64_t dl,uint64_t n){for(uint64_t i=0;i<n;i++){float x=load(a,al,i)*.5f+load(b,bl,i);store(d,dl,i,x);}}
void av_inplace(float*d,uint64_t dl,uint64_t n){for(uint64_t i=0;i<n;i++)store(d,dl,i,load(d,dl,i)+.125f);}
void av_offset(float*d,uint64_t dl,uint64_t s,uint64_t t,uint64_t n){for(uint64_t i=0;i<n;i++){if(i>UINT64_MAX-s||i>UINT64_MAX-t)tn_arith_trap(0);store(d,dl,t+i,load(d,dl,s+i)+.125f);}}
void av_checked(uint32_t*a,uint64_t al,uint32_t*d,uint64_t dl,uint64_t n){for(uint64_t i=0;i<n;i++){if(i>=al)tn_bounds_fail();uint32_t x=a[i];if(x==UINT32_MAX)tn_arith_trap(0);if(i>=dl)tn_bounds_fail();d[i]=x+1;}}
float av_ordered(float*a,uint64_t al,uint64_t n){float s=0;for(uint64_t i=0;i<n;i++)s+=load(a,al,i);return s;}
#endif

int main(int argc,char**argv){
 if(argc!=6)return 2;
 int kind=atoi(argv[1]),scenario=atoi(argv[4]),pattern=atoi(argv[5]);
 size_t n=(size_t)strtoull(argv[2],0,10),rounds=(size_t)strtoull(argv[3],0,10);
 assert(kind>=1&&kind<=5&&n<=1048576&&rounds>0&&rounds<=4096);
 size_t physical=2*n+32;float*a=calloc(physical,4),*b=calloc(physical,4),*d=calloc(physical,4),*expect=calloc(physical,4);assert(a&&b&&d&&expect);
 for(size_t i=0;i<physical;i++){a[i]=input(i);b[i]=input(i+7);d[i]=kind==1||kind==4?-99.0f:input(i);}
 uint32_t special[]={0,0x80000000,0x00000001,0x80000001,0x007fffff,0x00800000,0x7f7fffff,0xff7fffff,0x7f800000,0xff800000,0x7fc00001,0xffc00003};
 if(pattern==1){for(size_t i=0;i<physical;i++){a[i]=number(special[i%12]);b[i]=number(special[(i+3)%12]);d[i]=a[i];}}
 if(pattern==2){float v[]={1e20f,1.f,-1e20f,3.f};for(size_t i=0;i<physical;i++)a[i]=v[i%4];}
 uint32_t*ua=calloc(physical,4),*ud=calloc(physical,4),*ue=calloc(physical,4);assert(ua&&ud&&ue);
 for(size_t i=0;i<physical;i++){ua[i]=(uint32_t)(i%251);ud[i]=0xdeadbeef;}
 if(kind==4&&scenario==4)ua[n>2?2:0]=UINT32_MAX;
 memcpy(expect,d,physical*4);memcpy(ue,ud,physical*4);watched=kind==4?(const void*)ud:(const void*)d;watched_len=physical;watched_integer=kind==4;
 uint64_t al=physical,bl=physical,dl=physical;size_t src=0,dst=0;
 if(kind==3){if(scenario==1)dst=1;if(scenario==2)src=1;if(scenario==3)dst=n+1;}
 if(kind==3&&scenario>=8){dl=10;if(scenario==8)dst=4;if(scenario==9)src=4;if(scenario==10)src=11;if(scenario==11)dst=11;if(scenario==12)src=SIZE_MAX;if(scenario==13)dst=SIZE_MAX;if(scenario==14)src=dst=9;if(scenario==15)src=dst=10;}
 if(scenario==5&&kind==1)dl=n>3?3:0;
 if(scenario==6&&kind==1)al=n>2?2:0;
 if(scenario==7&&kind==1)bl=n>1?1:0;
 float reduction=0;
 uint64_t start=perf_now();
 for(size_t r=0;r<rounds;r++){
  perf_opaque(a);perf_opaque(b);perf_opaque(d);
#ifdef AV_EAGER
  if(kind==1&&(n>al||n>bl||n>dl))tn_bounds_fail();
#endif
#ifdef AV_WRONG_RECURRENCE
  if(kind==3&&scenario==1){for(size_t i=0;i<n;i+=8){size_t k=0;float tmp[8];for(;k<8&&i+k<n;k++)tmp[k]=d[i+k]+.125f;for(size_t j=0;j<k;j++)d[i+1+j]=tmp[j];}continue;}
#endif
  if(kind==1)av_axpy(a,al,scenario==1?a:b,bl,d,dl,n);
  if(kind==2)av_inplace(d,dl,n);
  if(kind==3)av_offset(d,dl,src,dst,n);
  if(kind==4)av_checked(ua,al,ud,dl,n);
  if(kind==5)reduction=av_ordered(a,al,n);
 }
 uint64_t elapsed=perf_now()-start;
 if(scenario>=4&&scenario<=13&&n>0){fputs("expected trap did not occur\n",stderr);return 90;}
 float expected_sum=0;
 for(size_t r=0;r<rounds;r++){
  if(kind==5){expected_sum=0;for(size_t i=0;i<n;i++)expected_sum=rounded_add(expected_sum,a[i]);}
  else for(size_t i=0;i<n;i++){
   if(kind==1)expect[i]=rounded_add(rounded_mul(a[i],.5f),scenario==1?a[i]:b[i]);
   if(kind==2)expect[i]=rounded_add(expect[i],.125f);
   if(kind==3)expect[dst+i]=rounded_add(expect[src+i],.125f);
   if(kind==4)ue[i]=ua[i]+1;
  }
 }
 if(kind==5){if(!equal(reduction,expected_sum)){fprintf(stderr,"reduction mismatch %08x != %08x\n",bits(reduction),bits(expected_sum));return 91;}printf("hash=%llu ns=%llu result=%u\n",(unsigned long long)digest(&reduction,1,0),(unsigned long long)elapsed,bits(reduction));}
 else {for(size_t i=0;i<physical;i++){if(kind==4?ud[i]!=ue[i]:!equal(d[i],expect[i])){fprintf(stderr,"field mismatch at %zu: %08x != %08x\n",i,kind==4?ud[i]:bits(d[i]),kind==4?ue[i]:bits(expect[i]));return 92;}}printf("hash=%llu ns=%llu result=0\n",(unsigned long long)digest(kind==4?(const void*)ud:(const void*)d,physical,kind==4),(unsigned long long)elapsed);}
 free(a);free(b);free(d);free(expect);free(ua);free(ud);free(ue);return 0;
}
