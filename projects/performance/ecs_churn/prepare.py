"""Local reference copy plus explicitly labelled workload/audit helpers."""
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
REFERENCE = ROOT / 'tools/benchmarks/ecs_memory/ecs-tn/src'

APPEND = '''
// STUDY ONLY: unchanged reference above, construction policy exposed below.
export function study_unreserved(n:usize):World {
 let w=World.new();
 let i:usize=0;while(i<n){
  let e=w.spawn();w.add_position(e,Position(as_f32(i),as_f32(i)));
  if(i%2==0){w.add_velocity(e,Velocity(1.0,1.0));}
  if(i%4==0){w.add_player(e,Player(100,0));}
  if(i%8==0){w.add_transform(e,Transform([1.0;16]));}
  i=i+1;
 }return w;
}
extern(native) function ec_check(ok:i32):void;
trusted function study_check(ok:bool):void {ec_check(if(ok){1;}else{0;});}
extern(native) function ec_audit(p:usize,count:usize,kind:usize,stride:usize,passes:usize,mutate:i32):u64;
trusted function audit_array<T>(read a:array.Array<T>,kind:usize,stride:usize,passes:usize):u64 {
 if(a.len()==0){return 0;}
 let data=a.slice();return ec_audit(address_of(data[0]),a.len(),kind,stride,passes,0);
}
export trusted function study_audit(read w:World,read q:PVQuery,n:usize,passes:usize,mutate:bool):u64 {
 study_check(w.entities.len()==n);study_check(w.next_entity==as_u32(n));
 study_check(w.positions.len()==n);study_check(w.velocities.len()==stride_count(n,2));
 study_check(w.players.len()==stride_count(n,4));study_check(w.transforms.len()==stride_count(n,8));
 study_check(q.len()==stride_count(n,2));study_check(q.pairs.len()==q.len()*2);
 study_check(size_of<Position>()==8);study_check(size_of<Velocity>()==8);
 study_check(size_of<Player>()==2);study_check(size_of<Transform>()==64);
 let fields:u64=0;
 fields=fields+audit_array(w.entities,0,1,passes);
 fields=fields+audit_array(w.positions.dtoe,0,1,passes);
 fields=fields+audit_array(w.velocities.dtoe,0,2,passes);
 fields=fields+audit_array(w.players.dtoe,0,4,passes);
 fields=fields+audit_array(w.transforms.dtoe,0,8,passes);
 fields=fields+audit_array(w.positions.sparse,1,1,passes);
 fields=fields+audit_array(w.velocities.sparse,1,2,passes);
 fields=fields+audit_array(w.players.sparse,1,4,passes);
 fields=fields+audit_array(w.transforms.sparse,1,8,passes);
 fields=fields+audit_array(w.positions.dense,2,1,passes);
 fields=fields+audit_array(w.velocities.dense,3,2,passes);
 fields=fields+audit_array(w.players.dense,4,4,passes);
 fields=fields+audit_array(w.transforms.dense,5,8,passes);
 fields=fields+audit_array(q.pairs,6,2,passes);
 if(mutate && n>0){let data=w.positions.dense.slice();ec_audit(address_of(data[0]),n,2,1,passes,1);}
 return fields;
}
'''

MAIN = '''import ecs;
import core.mem;
extern(native) function ec_n():usize;
extern(native) function ec_rounds():usize;
extern(native) function ec_case():usize;
extern(native) function ec_mutate():i32;
extern(native) function ec_now():u64;
extern(native) function ec_phase(p:usize):void;
extern(native) function ec_snapshot():void;

trusted function main():void {
 let n=ec_n();let rounds=ec_rounds();let policy=ec_case();
 let fields:u64=0;let build_ns:u64=0;let plan_ns:u64=0;let move_ns:u64=0;let drop_ns:u64=0;
 let c0=mem.alloc_count();let f0=mem.free_count();
 if(policy<2){
  let r:usize=0;while(r<rounds){
   let dt:u64=0;
   {ec_phase(2);let t=ec_now();
    let w=if(policy==1){ecs.build_world(n);}else{ecs.study_unreserved(n);};build_ns=build_ns+ec_now()-t;
    {ec_phase(3);t=ec_now();
     let q=w.query_pv_with_capacity(if(policy==1){ecs.count_velocities(w);}else{0;});
     plan_ns=plan_ns+ec_now()-t;
     ec_phase(4);t=ec_now();ecs.movement_place(write q);move_ns=move_ns+ec_now()-t;
     ec_phase(7);fields=fields+ecs.study_audit(w,q,n,1,ec_mutate());
     ec_phase(5);dt=ec_now();
    }drop_ns=drop_ns+ec_now()-dt;
    ec_phase(6);dt=ec_now();
   }drop_ns=drop_ns+ec_now()-dt;r=r+1;
  }
 }else{
  ec_phase(1);
  {let w=ecs.build_world(n);
   if(policy==2){let r:usize=0;while(r<rounds){let dt:u64=0;
    {ec_phase(3);let t=ec_now();let q=w.query_pv_with_capacity(ecs.count_velocities(w));plan_ns=plan_ns+ec_now()-t;
     ec_phase(4);t=ec_now();ecs.movement_place(write q);move_ns=move_ns+ec_now()-t;
     ec_phase(7);fields=fields+ecs.study_audit(w,q,n,r+1,ec_mutate());ec_phase(5);dt=ec_now();
    }drop_ns=drop_ns+ec_now()-dt;r=r+1;
   }}else{
    ec_phase(1);
    {let q=w.query_pv_with_capacity(ecs.count_velocities(w));let r:usize=0;while(r<rounds){
      ec_phase(4);let t=ec_now();q.reset();ecs.movement_place(write q);move_ns=move_ns+ec_now()-t;
      ec_phase(7);fields=fields+ecs.study_audit(w,q,n,r+1,ec_mutate());r=r+1;
     }ec_phase(5);
    }
   }ec_phase(6);
  }
 }
 ec_phase(0);
 let c=mem.alloc_count()-c0;let f=mem.free_count()-f0;
 print("fields=");print(fields);print(" build_ns=");print(build_ns);print(" plan_ns=");print(plan_ns);
 print(" move_ns=");print(move_ns);print(" drop_ns=");print(drop_ns);
 print(" allocs=");print(c);print(" frees=");println(f);ec_snapshot();
}
'''


def prepare(out):
    out.mkdir(parents=True, exist_ok=True)
    original = (REFERENCE / 'ecs.tn').read_bytes()
    (out / 'ecs.tn').write_bytes(original + APPEND.encode())
    (out / 'bench.tn').write_text(MAIN.replace('ec_mutate())','ec_mutate()!=0)'), encoding='utf-8')
    (out / 'reference_ecs.tn').write_bytes(original)
    (out / 'reference_churn.tn').write_bytes((REFERENCE / 'bench_churn.tn').read_bytes())


if __name__ == '__main__':
    prepare(HERE / 'target' / 'prepared')
