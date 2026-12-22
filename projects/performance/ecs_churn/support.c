#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <time.h>
#endif
uint64_t ec_current_phase;
static uint64_t setting(const char *key, uint64_t fallback) {
 const char *s=getenv(key); if(!s)return fallback; char *end;
 unsigned long long n=strtoull(s,&end,10);if(!*s||*end||*s=='-')abort();return n;
}
uint64_t ec_n(void){uint64_t n=setting("EC_N",4096);if(n>50000)abort();return n;}
uint64_t ec_rounds(void){uint64_t n=setting("EC_ROUNDS",4);if(!n||n>128)abort();return n;}
uint64_t ec_case(void){uint64_t n=setting("EC_CASE",1);if(n>3)abort();return n;}
int32_t ec_mutate(void){return setting("EC_MUTATE",0)!=0;}
void ec_phase(uint64_t p){if(p>7)abort();ec_current_phase=p;}
void ec_check(int32_t ok){if(!ok){fputs("structural mismatch\n",stderr);exit(74);}}
uint64_t ec_now(void){
 if(!setting("EC_TIMING",0))return 0;
#ifdef _WIN32
 LARGE_INTEGER v,f;if(!QueryPerformanceCounter(&v)||!QueryPerformanceFrequency(&f))abort();
 return (uint64_t)(v.QuadPart/f.QuadPart)*1000000000ULL+(uint64_t)(v.QuadPart%f.QuadPart)*1000000000ULL/f.QuadPart;
#else
 struct timespec t;if(clock_gettime(CLOCK_MONOTONIC,&t))abort();return (uint64_t)t.tv_sec*1000000000ULL+t.tv_nsec;
#endif
}
uint64_t ec_audit(uint64_t address,uint64_t count,uint64_t kind,uint64_t stride,uint64_t passes,int32_t mutate){
 uint32_t *u=(uint32_t*)(uintptr_t)address;float *f=(float*)(uintptr_t)address;uint8_t *b=(uint8_t*)(uintptr_t)address;
 if(mutate){/* Compensating field change preserves x+y; full oracle must reject. */f[0]+=1.0f;f[1]-=1.0f;}
 uint64_t fields=0;
 for(uint64_t i=0;i<count;i++){
  int ok=1;
  if(kind==0){ok=u[i]==i*stride;fields++;}
  else if(kind==1){ok=u[i]==(i%stride==0?i/stride:0);fields++;}
  else if(kind==2){float x=(float)i+(i%2==0?(float)passes:0.0f);ok=f[2*i]==x&&f[2*i+1]==x;fields+=2;}
  else if(kind==3){ok=f[2*i]==1.0f&&f[2*i+1]==1.0f;fields+=2;}
  else if(kind==4){ok=b[2*i]==100&&b[2*i+1]==0;fields+=2;}
  else if(kind==5){for(uint64_t j=0;j<16;j++)ok=ok&&f[16*i+j]==1.0f;fields+=16;}
  else if(kind==6){ok=u[i]==(i%2==0?i:i/2);fields++;}
  else abort();
  if(!ok){fprintf(stderr,"field mismatch kind=%llu row=%llu\n",(unsigned long long)kind,(unsigned long long)i);exit(73);}
 }return fields;
}
#ifndef EC_OBSERVER
void ec_snapshot(void){}
#endif
