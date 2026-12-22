"""Deterministic fixtures. No compiler invocation or timing."""
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]

SOURCE = '''import alloc.array;
import core.mem;
extern(C) function abort():void;
extern(native) function or_n():u64;
extern(native) function or_rounds():u64;
extern(native) function or_case():u64;
extern(native) function or_now():u64;
extern(native) function or_begin():void;
extern(native) function or_end():void;
extern(native) function or_audit(p:usize,n:usize,frame:u64,tag:u64,stamp:u64):u64;
trusted function check(ok:bool):void {if(!ok){abort();}}
trusted function u(v:u64):usize {return try try_cast<usize>(v) else {check(false);return 0;};}
function z(v:usize):u64 {return try try_cast<u64>(v) else {return 0;};}
struct Row {a:u64,b:u64,c:u64,d:u64,}
struct Owner {rows:array.Array<Row>,tag:u64,stamp:u64,}
// Deliberately no views, raw addresses, or foreign calls in the factory.
function factory(n:usize,frame:u64):Owner {
 let rows=array.Array<Row>.with_capacity(n);
 let i:usize=0;while(i<n){let v=frame*17+z(i)*13;
  rows.push(Row(v,v+101,v+202,v+303));i=i+1;}
 return Owner(rows,frame*19+7,z(n)*23+11);
}
function fill(write out:Owner,n:usize,frame:u64):void {
 out.rows.clear();let i:usize=0;while(i<n){let v=frame*17+z(i)*13;
  out.rows.push(Row(v,v+101,v+202,v+303));i=i+1;}
 out.tag=frame*19+7;out.stamp=z(n)*23+11;
}
trusted function audit(read out:Owner,n:usize,frame:u64):u64 {
 check(out.rows.len()==n);check(size_of<Row>()==32);
 let p:usize=0;
 if(n>0){let s=out.rows.slice();p=address_of(s[0]);}
 return or_audit(p,n,frame,out.tag,out.stamp);
}
trusted function independent():void {
 let a=factory(17,5);let b=factory(1,9);
 let sa=audit(a,17,5);let sb=audit(b,1,9);
 check(sa>0 && sb>0);
}
trusted function main():void {
 independent();
 let n=u(or_n());let rounds=or_rounds();let policy=or_case();
 let elapsed:u64=0;let sum:u64=0;let frame:u64=0;
 let c=mem.alloc_count();let f=mem.free_count();or_begin();
 if(policy==2){
  let t=or_now();let drop_start:u64=0;
  {let out=Owner(array.Array<Row>.with_capacity(n),0,0);
   elapsed=elapsed+or_now()-t;
   while(frame<rounds){t=or_now();fill(write out,n,frame);
    elapsed=elapsed+or_now()-t;sum=sum+audit(out,n,frame);frame=frame+1;}
   drop_start=or_now();
  }elapsed=elapsed+or_now()-drop_start;
 }else{
  while(frame<rounds){let t=or_now();let drop_start:u64=0;
   {let out:Owner;
    if(policy==0){out=factory(n,frame);}
    else{out=Owner(array.Array<Row>.with_capacity(n),0,0);fill(write out,n,frame);}
    elapsed=elapsed+or_now()-t;sum=sum+audit(out,n,frame);drop_start=or_now();
   }elapsed=elapsed+or_now()-drop_start;frame=frame+1;
  }
 }
 let allocs=mem.alloc_count()-c;let frees=mem.free_count()-f;or_end();
 print("ns=");print(elapsed);print(" checksum=");print(sum);
 print(" fields=");print(rounds*(z(n)*4+2));
 print(" allocs=");print(allocs);print(" frees=");println(frees);
}
'''


def prepare(dest=HERE):
    dest.mkdir(parents=True, exist_ok=True)
    (dest / 'bench.tn').write_text(SOURCE, encoding='utf-8')
    # Never enters stock samples. Parent is correcting this baseline-native bug.
    named = SOURCE.replace('return Owner(rows,frame*19+7,z(n)*23+11);',
                           'let named=Owner(rows,frame*19+7,z(n)*23+11);return named;')
    (dest / 'named_control.tn').write_text(named, encoding='utf-8')


if __name__ == '__main__':
    prepare()
