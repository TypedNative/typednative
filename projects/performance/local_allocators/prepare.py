"""Generate small fixtures; never invokes a compiler or measures performance."""
from pathlib import Path

HERE = Path(__file__).resolve().parent
POLICIES = ('system_growth', 'system_exact', 'fixed_exact', 'arena_cold', 'arena_warm')

HEADER = '''import alloc.array;
import alloc.allocator;
import core.mem;
extern(C) function abort():void;
trusted function check(ok:bool):void {if(!ok){abort();}}
extern(native) function la_n():u64;
extern(native) function la_rounds():u64;
extern(native) function la_now():u64;
extern(native) function la_backing():u64;
extern(native) function la_release(p:u64):void;
extern(native) function la_audit(p:usize,n:u64,frame:u64):u64;
trusted function u(v:u64):usize {return try try_cast<usize>(v) else {check(false);return 0;};}
struct Row {a:u64,b:u64,c:u64,d:u64,}
'''


def source(policy):
    result_fields = [('ns', 'elapsed')] + [(x, x) for x in
        'allocs frees ctor_ns ctor_allocs total_allocs total_frees checksum used reserved live retained'.split()]
    result_fields = [(key, 'sum' if key == 'checksum' else variable) for key, variable in result_fields]
    report = ''.join(f'print("{" " if i else ""}{key}=");'
                     f'{"println" if i == len(result_fields)-1 else "print"}({variable});'
                     for i, (key, variable) in enumerate(result_fields))
    fixed = policy == 'fixed_exact'
    arena = policy.startswith('arena_')
    local = fixed or arena
    ctor = ('scratch.FixedBufferAllocator.from_raw_parts(Ptr<u8>.from_address(u(backing)),131136)'
            if fixed else 'scratch.ArenaAllocator.new(4096)' if arena else 'allocator.SystemAllocator()')
    stats = '''testing.assert(owner.live_allocations()==1);
     testing.assert(!owner.reset());''' if fixed else '''testing.assert(owner.live_allocations()==1);
     testing.assert(!owner.reset(budget));''' if arena else ''
    # Failed reset is an outside-interval functional guard; never part of timing.
    snapshot = '''used=owner.used();reserved=owner.reserved();live=owner.live_allocations();''' if local else ''
    reset = ('testing.assert(owner.reset());' if fixed else
             'testing.assert(owner.reset(budget));' if arena else '')
    reset_checks = '''testing.assert(owner.live_allocations()==0);
    testing.assert(owner.used()==0);retained=owner.reserved();''' if local else ''
    if arena:
        reset_checks += 'testing.assert(retained<=budget);'
    warmup = '''{
   let warm=array.Array<Row>.with_allocator(write owner);warm.reserve(n);
   let i:usize=0;while(i<n){warm.push(Row(0,0,0,0));i=i+1;}
  }
  testing.assert(owner.reset(budget));
  testing.assert(owner.reserved()>0);
''' if policy == 'arena_warm' else ''
    text = ('import alloc.scratch;\n' if local else '') + HEADER + f'''
trusted function main():void {{
 check(size_of<Row>()==32);
 let n=u(la_n());let rounds=la_rounds();
 let backing:u64=0;{'backing=la_backing();' if fixed else ''}
 let budget:usize={'131136' if policy == 'arena_warm' else '0'};
 let elapsed:u64=0;let allocs:u64=0;let frees:u64=0;let sum:u64=0;
 let used:usize=0;let reserved:usize=0;let live:usize=0;let retained:usize=0;
 let ctor_allocs:u64=0;let ctor_ns:u64=0;let total_allocs:u64=0;let total_frees:u64=0;
 let lifecycle_c=mem.alloc_count();let lifecycle_f=mem.free_count();
 {{
  let c0=mem.alloc_count();let t0=la_now();
  let owner={ctor};
  ctor_ns=la_now()-t0;ctor_allocs=mem.alloc_count()-c0;
  {warmup}
  let frame:u64=0;
  while(frame<rounds) {{
   let drop_t:u64=0;let drop_c:u64=0;let drop_f:u64=0;
   {{
    let c=mem.alloc_count();let f=mem.free_count();let t=la_now();
    let rows=array.Array<Row>.with_allocator(write owner);
    {'' if policy == 'system_growth' else 'rows.reserve(n);'}
    let i:usize=0;while(i<n) {{
     let k=try try_cast<u64>(i) else {{testing.assert(false);return;}};
     let v=frame*17+k*13;rows.push(Row(v,v+101,v+202,v+303));i=i+1;
    }}
    elapsed=elapsed+la_now()-t;
    allocs=allocs+mem.alloc_count()-c;frees=frees+mem.free_count()-f;
    testing.assert(rows.len()==n);
    {{let data=rows.slice();sum=sum+la_audit(address_of(data[0]),la_n(),frame);}}
    {stats}
    {snapshot}
    drop_c=mem.alloc_count();drop_f=mem.free_count();drop_t=la_now();
   }}
   {reset}
   elapsed=elapsed+la_now()-drop_t;
   allocs=allocs+mem.alloc_count()-drop_c;frees=frees+mem.free_count()-drop_f;
   {reset_checks}
   frame=frame+1;
  }}
 }}
 total_allocs=mem.alloc_count()-lifecycle_c;total_frees=mem.free_count()-lifecycle_f;
 {'la_release(backing);' if fixed else ''}
 {report}
}}
'''
    return text.replace('testing.assert(', 'check(')


def prepare():
    for policy in POLICIES:
        (HERE / f'{policy}.tn').write_text(source(policy), encoding='utf-8')


if __name__ == '__main__':
    prepare()
    print('Prepared five fixtures; no compiler, executable, or clock invoked.')
