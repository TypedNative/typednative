"""Generate real TN kernels; fresh owning slices deliberately use ArrayCtor literals."""
from pathlib import Path

HERE = Path(__file__).resolve().parent
CAPACITY = 4096
KINDS = {
    1: "fixed_f64", 2: "integer_copy", 3: "nonzero_f64",
    4: "fresh_f32", 5: "bounded_capacity", 6: "bounded_length",
    7: "library_unknown",
}

HEADER = '''import core.mem;
import core.testing;
import alloc.array;
extern(native) function perf_case():u64;
extern(native) function perf_n():u64;
extern(native) function perf_rounds():u64;
extern(native) function perf_now():u64;
extern(native) function audit_f64(actual:f64,expected:f64):u64;
extern(native) function audit_i32(actual:i32,expected:i32):u64;
extern(native) function native_audit(actual:f32,expected:f32):u64;
function u(v:u64):usize {return try try_cast<usize>(v) else {testing.assert(false);return 0;};}
function f(v:usize):f32 {return try try_cast<f32>(v) else {testing.assert(false);return 0.0;};}
function d(v:usize):f64 {return try try_cast<f64>(v) else {testing.assert(false);return 0.0;};}
function k(v:usize):i32 {return try try_cast<i32>(v) else {testing.assert(false);return 0;};}
function result(sum:u64,time:u64,allocs:u64,frees:u64):void {
 print("checksum=");print(sum);print(" ns=");print(time);
 print(" allocs=");print(allocs);print(" frees=");println(frees);
}
'''


def kernel(kind):
    name = KINDS[kind]
    ty = 'i32' if kind == 2 else 'f64' if kind in (1, 3) else 'f32'
    cast = {'i32': 'k', 'f64': 'd', 'f32': 'f'}[ty]
    zero = '0' if ty == 'i32' else '0.0'
    fresh = kind in (4, 6)
    # Explicit dynamic-representation builtin [T], not library Array nor ArrayRepeat.
    ctor = '[' + ','.join([zero] * CAPACITY) + ']' if fresh else f'[{zero};{CAPACITY}]'
    storage = f'[{ty}]' if fresh else f'[{ty};{CAPACITY}]'
    bound = 'a.len()' if kind == 4 else 'n' if kind in (5, 6) else str(CAPACITY)
    guard = f'if(n>{CAPACITY}){{testing.assert(false);return;}}' if kind == 5 else (
        'if(n>a.len()){testing.assert(false);return;}' if kind == 6 else '')
    start = 3 if kind == 3 else 0
    initial = f'{cast}(j%97)' + ('' if ty == 'i32' else '*0.125+0.25')
    op = 'dst[i]=a[i];' if kind == 2 else 'dst[i]=dst[i]+a[i]*seed;'
    expected = 'original' if kind == 2 else f'original*{cast}(rounds+rounds/2)'
    audit = {'i32': 'audit_i32', 'f64': 'audit_f64', 'f32': 'native_audit'}[ty]
    return f'''function {name}(n:usize,rounds:usize):void {{
 let a:{storage}={ctor};let dst:{storage}={ctor};
 {guard}
 let j:usize=0;while(j<{CAPACITY}){{a[j]={initial};j=j+1;}}
 let initial=mem.black_box<{ty}>({cast}(1));
 let count=mem.alloc_count();let releases=mem.free_count();
 let begin=perf_now();let r:usize=0;
 while(r<rounds){{
  let seed=mem.black_box<{ty}>(initial+{cast}(r%2));
  {'a[0]=seed;' if kind == 2 else ''}
  let i:usize={start};while(i<{bound}){{{op}i=i+1;}}
  r=r+1;
 }}
 let elapsed=perf_now()-begin;
 let allocs=mem.alloc_count()-count;let frees=mem.free_count()-releases;
 let checksum:u64=0;j=0;
 while(j<{CAPACITY}){{
  let original={initial};let expected:{ty}={zero};
  if(j>={start} && j<{bound}){{expected={expected};}}
  {'if(j==0 && rounds>0){expected=initial+k((rounds-1)%2);}' if kind == 2 else ''}
  {'if(rounds==0){expected=0;}' if kind == 2 else ''}
  checksum=checksum+{audit}(dst[j],expected);
  let source_expected=original;
  {'if(j==0 && rounds>0){source_expected=initial+k((rounds-1)%2);}' if kind == 2 else ''}
  checksum=checksum+{audit}(a[j],source_expected);
  j=j+1;
 }}
 result(checksum,elapsed,allocs,frees);
}}
'''


CONTROL = '''function unknown_view(write a:Slice<f32>,n:usize,seed:f32):void {
 let i:usize=0;while(i<n){a[i]=a[i]+seed;i=i+1;}
}
function library_unknown(n:usize,rounds:usize):void {
 let a=array.Array<f32>.with_capacity(n);let j:usize=0;
 while(j<n){a.push(f(j%97)*0.125+0.25);j=j+1;}
 let initial=mem.black_box<f32>(1.0);
 let count=mem.alloc_count();let releases=mem.free_count();let begin=perf_now();
 let r:usize=0;while(r<rounds){
  let seed=mem.black_box<f32>(initial+f(r%2));
  {let write view=a.slice_mut();unknown_view(write view,n,seed);}r=r+1;
 }
 let elapsed=perf_now()-begin;
 let allocs=mem.alloc_count()-count;let frees=mem.free_count()-releases;
 let checksum:u64=0;{let view=a.slice();j=0;while(j<n){
  testing.assert(view[j]==f(j%97)*0.125+0.25+f(rounds+rounds/2));
  checksum=checksum+(try try_cast<u64>(view[j]*64.0) else {testing.assert(false);return;});j=j+1;
 }}result(checksum,elapsed,allocs,frees);
}
'''


def source():
    text = HEADER + ''.join(kernel(k) for k in range(1, 7)) + CONTROL
    text += f'''function main():void {{
 let kind=u(perf_case());let n=u(perf_n());let rounds=u(perf_rounds());
 testing.assert(kind>=1 && kind<=7);testing.assert(n<={CAPACITY});
 testing.assert(rounds<=2000);
'''
    for k, name in KINDS.items():
        text += f'if(kind=={k}){{{name}(n,rounds);return;}}\n'
    return text + '}\n'


if __name__ == '__main__':
    (HERE/'bench.tn').write_text(source(), encoding='utf-8')
