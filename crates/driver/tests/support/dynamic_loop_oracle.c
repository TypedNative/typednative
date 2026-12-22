#include <stdint.h>
#include <stdlib.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#ifdef _WIN32
#include <io.h>
#define DG_WRITE _write
#else
#include <unistd.h>
#define DG_WRITE write
#endif
#define CAP 67
static void *ga,*gb; static uintptr_t gh; static size_t gkind,gcase;
static size_t fast_visits,scalar_visits;static int require_scalar;
void dg_route(size_t fast){if(fast)fast_visits++;else scalar_visits++;}
size_t dg_case(void){const char *s=getenv("DG_CASE");return s?(size_t)strtoull(s,0,10):0;}
size_t dg_n(void){const char *s=getenv("DG_N");return dg_case()==7?SIZE_MAX:(s?(size_t)strtoull(s,0,10):17);}
static double value(void *p,size_t i){return gkind==4?(double)((float*)p)[i]:((double*)p)[i];}
static void on_abort(int sig){
 (void)sig;int ok=1;size_t prefix=(gcase==4||gcase==5)?3:0;
 if(gcase==6||gcase==10)ok=gh && *(size_t*)(gh+8)==0;
 if((gcase<4||gcase>8)&&gcase!=10&&gcase!=11&&gcase!=12)ok=0;
 for(size_t i=0;i<CAP;i++){
  double a=(gcase==6&&i==0)?-0.5:(double)(i+1);
  double b=i<prefix?2.0*(double)(i+1)+1.0:-1000.0-(double)i;
  ok=ok&&value(ga,i)==a&&value(gb,i)==b;
 }
 if(require_scalar)ok=ok&&scalar_visits>0&&fast_visits==0;
 if(ok){const char m[]="partial-ok\n";DG_WRITE(2,m,sizeof(m)-1);}
 _Exit(ok?73:74);
}
void dg_watch(uintptr_t a,uintptr_t b,uintptr_t header,size_t kind,size_t mode){
 ga=(void*)a;gb=(void*)b;gh=header;gkind=kind;gcase=mode;fast_visits=scalar_visits=0;const char *r=getenv("DG_REQUIRE_SCALAR");require_scalar=r&&*r=='1';signal(SIGABRT,on_abort);
}
void dg_unexpected(void){_Exit(74);}
void dg_finish(size_t n){
 float af[CAP],bf[CAP];double ad[CAP],bd[CAP];
 for(size_t i=0;i<CAP;i++){af[i]=(float)(i+1);bf[i]=-1000.0f-(float)i;ad[i]=(double)(i+1);bd[i]=-1000.0-(double)i;}
 if(n>65||(gcase>=4&&gcase<=8))abort();
 for(size_t i=0;i<n;i++){
  if(gcase==0){float f=af[i]*2.0f;bf[i]=f+1.0f;double d=ad[i]*2.0;bd[i]=d+1.0;}
  else if(gcase==1){float f=af[i]*2.0f;af[i+1]=f+1.0f;double d=ad[i]*2.0;ad[i+1]=d+1.0;}
  else if(gcase==2){float f=af[i+1]*2.0f;af[i]=f+1.0f;double d=ad[i+1]*2.0;ad[i]=d+1.0;}
  else {float f=af[i]*2.0f;af[i]=f+1.0f;double d=ad[i]*2.0;ad[i]=d+1.0;}
 }
 const char *mut=getenv("DG_MUTATE");
 if(mut&&*mut=='1'){if(gkind==4){((float*)ga)[0]+=1;((float*)ga)[1]-=1;}else{((double*)ga)[0]+=1;((double*)ga)[1]-=1;}}
 for(size_t i=0;i<CAP;i++)if(value(ga,i)!=(gkind==4?(double)af[i]:ad[i])||value(gb,i)!=(gkind==4?(double)bf[i]:bd[i])){fputs("field mismatch\n",stderr);_Exit(75);}
 puts("ok");
}

void dg_header_ok(void){
 int ok=gcase==6&&gkind==8&&gh&&*(size_t*)(gh+8)==0;
 if(require_scalar)ok=ok&&scalar_visits>0&&fast_visits==0;
 if(!ok)_Exit(74);puts("header-ok");
}
