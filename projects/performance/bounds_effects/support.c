#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <windows.h>
static size_t rounds; static int timing;
size_t be_rounds(void) {
 const char *s=getenv("BE_ROUNDS");rounds=s?(size_t)strtoull(s,0,10):128;
 if(!rounds||rounds>1024)abort();
 const char *t=getenv("BE_TIMING");timing=t&&*t=='1';return rounds;
}
uint64_t be_now(void) {
 if(!timing)return 0;LARGE_INTEGER v,f;
 if(!QueryPerformanceCounter(&v)||!QueryPerformanceFrequency(&f))abort();
 return (uint64_t)(v.QuadPart/f.QuadPart)*1000000000ULL+(uint64_t)(v.QuadPart%f.QuadPart)*1000000000ULL/f.QuadPart;
}
void be_barrier(void) {}
uint64_t be_audit(size_t value,size_t index) {
 if(index>=1024)abort();const char *mut=getenv("BE_MUTATE");
 if(index==0&&mut&&*mut=='1')value++;
 if(value!=rounds){fprintf(stderr,"field mismatch %llu\n",(unsigned long long)index);exit(73);}
 return value;
}
