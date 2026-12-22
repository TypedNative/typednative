#include <immintrin.h>
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <stdio.h>
#include <assert.h>
extern uint64_t perf_case(void),perf_n(void),perf_rounds(void),perf_now(void);
extern void perf_opaque(void*);
extern uint64_t native_audit(float,float);
typedef struct { _Alignas(16) float lane[4]; } Padded;
typedef struct { float lane[3]; } Packed;
_Static_assert(sizeof(Padded)==16 && _Alignof(Padded)==16,"padded layout");
_Static_assert(sizeof(Packed)==12,"packed layout");
static float value(size_t i,size_t j){return (float)((i*5+j*3)%97)*0.125f;}
static __m128 factory(__m128 a,__m128 b){return _mm_add_ps(_mm_mul_ps(a,_mm_set1_ps(0.5f)),b);}
static void axpy4(const float*a,const float*b,float*out){_mm_storeu_ps(out,factory(_mm_loadu_ps(a),_mm_loadu_ps(b)));}
static void transform(const float*m,const float*a,float*out){
 __m128 x=_mm_mul_ps(_mm_loadu_ps(m),_mm_set1_ps(a[0]));
 x=_mm_add_ps(x,_mm_mul_ps(_mm_loadu_ps(m+4),_mm_set1_ps(a[1])));
 x=_mm_add_ps(x,_mm_mul_ps(_mm_loadu_ps(m+8),_mm_set1_ps(a[2])));
 x=_mm_add_ps(x,_mm_mul_ps(_mm_loadu_ps(m+12),_mm_set1_ps(a[3])));
 _mm_storeu_ps(out,x);
}
int main(void){
 size_t kind=(size_t)perf_case(),n=(size_t)perf_n(),rounds=(size_t)perf_rounds();
 assert(kind>=1&&kind<=11&&n<=1048576&&rounds>0&&rounds<=4096);
 int scalar=kind>=5&&kind<=7;size_t stride=scalar?1:kind==8?3:4;
 size_t len=n*stride;float*a=calloc(len?len:1,sizeof(float));float*b=calloc(len?len:1,sizeof(float));float*out=calloc(len?len:1,sizeof(float));assert(a&&b&&out);
 for(size_t i=0;i<n;i++)for(size_t j=0;j<stride;j++){a[i*stride+j]=value(i,j);b[i*stride+j]=value(i,j+4);}
 float m[16]={1,.5f,.25f,0,.5f,1,0,.25f,.25f,0,1,.5f,0,.25f,.5f,1};
 uint64_t start=perf_now();
 for(size_t r=0;r<rounds;r++){
  perf_opaque(a);perf_opaque(b);perf_opaque(out);if(kind==4||kind==9)perf_opaque(m);
  if(scalar){size_t i=0;
   if(kind==5){for(;i<n-n%4;i+=4)axpy4(a+i,b+i,out+i);}
   if(kind==6){for(;i<n-n%8;i+=8){
#ifdef __AVX__
    _mm256_storeu_ps(out+i,_mm256_add_ps(_mm256_mul_ps(_mm256_loadu_ps(a+i),_mm256_set1_ps(.5f)),_mm256_loadu_ps(b+i)));
#else
    axpy4(a+i,b+i,out+i);axpy4(a+i+4,b+i+4,out+i+4);
#endif
   }}
   for(;i<n;i++)out[i]=a[i]*.5f+b[i];
  }else{for(size_t i=0;i<n;i++){
   if(kind==3){float p[4];_mm_storeu_ps(p,_mm_mul_ps(_mm_loadu_ps(a+4*i),_mm_loadu_ps(b+4*i)));out[4*i]=((p[0]+p[1])+p[2])+p[3];out[4*i+1]=0;out[4*i+2]=0;out[4*i+3]=0;}
   else if(kind==4||kind==9)transform(m,a+4*i,out+4*i);
   else if(kind==8){for(size_t j=0;j<3;j++)out[i*3+j]=a[i*3+j]*.5f+b[i*3+j];}
   else axpy4(a+4*i,b+4*i,out+4*i);
  }}
 }
 uint64_t elapsed=perf_now()-start;
#ifdef NATIVE_WRONG
 if(len>=2){out[0]+=1;out[1]-=1;} /* Same sum; full-field validation must fail. */
#endif
 uint64_t sum=0;
 for(size_t i=0;i<n;i++)for(size_t j=0;j<(kind==2?3:stride);j++){
  float expected=value(i,j)*.5f+value(i,j+4);
  if(kind==3){expected=0;if(j==0)expected=((value(i,0)*value(i,4)+value(i,1)*value(i,5))+value(i,2)*value(i,6))+value(i,3)*value(i,7);}
  if(kind==4||kind==9){expected=value(i,0)*m[j];for(size_t k=1;k<4;k++)expected+=value(i,k)*m[4*k+j];}
  sum+=native_audit(out[i*stride+j],expected);
 }
 printf("checksum=%llu ns=%llu allocs=0 frees=0\n",(unsigned long long)sum,(unsigned long long)elapsed);
 free(a);free(b);free(out);return 0;
}
