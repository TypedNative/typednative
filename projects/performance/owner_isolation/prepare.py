"""Whole lifecycle batches; full oracles run separately with clocks disabled."""
from pathlib import Path

HERE = Path(__file__).resolve().parent
PREFIX = (HERE.parent/'owner_returns/bench.tn').read_text(encoding='utf-8').split(
    'trusted function main():void {')[0]
MAIN = '''extern(native) function or_init():void;
extern(native) function or_validate():u64;
extern(native) function or_clock_control(count:u64,old:u64):u64;
extern(native) function or_empty(frame:u64):u64;
trusted function main():void {
 or_init();if(or_validate()!=0){independent();}
 let n=u(or_n());let rounds=or_rounds();let policy=or_case();
 let sum:u64=0;let frame:u64=0;let elapsed:u64=0;
 let c=mem.alloc_count();let f=mem.free_count();or_begin();
 if(policy==3 || policy==5){
  let old:u64=0;if(policy==3){old=1;}
  elapsed=or_clock_control(rounds,old);sum=rounds;
 }else{
  let start=or_now();
  if(policy==4){while(frame<rounds){sum=sum+or_empty(frame);frame=frame+1;}}
  else if(policy==2){
   {let out=Owner(array.Array<Row>.with_capacity(n),0,0);
    while(frame<rounds){fill(write out,n,frame);sum=sum+audit(out,n,frame);frame=frame+1;}
   }
  }else{
   while(frame<rounds){
    {let out:Owner;
     if(policy==0){out=factory(n,frame);}
     else{out=Owner(array.Array<Row>.with_capacity(n),0,0);fill(write out,n,frame);}
     sum=sum+audit(out,n,frame);
    }frame=frame+1;
   }
  }
  elapsed=or_now()-start;
 }
 let allocs=mem.alloc_count()-c;let frees=mem.free_count()-f;or_end();
 print("ns=");print(elapsed);print(" checksum=");print(sum);
 print(" allocs=");print(allocs);print(" frees=");println(frees);
}
'''


def prepare(dest):
    dest.mkdir(parents=True, exist_ok=True)
    for counted in (False, True):
        source = PREFIX+MAIN
        if not counted:
            source = 'function no_count():u64{return 0;}\n'+source.replace(
                'import core.mem;\n','').replace('mem.alloc_count()','no_count()').replace(
                'mem.free_count()','no_count()')
        (dest/('counted.tn' if counted else 'stock.tn')).write_text(source,encoding='utf-8')


if __name__ == '__main__':
    prepare(HERE)
