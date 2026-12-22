"""Generate concrete record widths; other workloads remain readable TN source."""
from pathlib import Path

HERE = Path(__file__).resolve().parent
HEADER = '''import alloc.array;
import core.mem;
import core.testing;
extern(native) function perf_case(): u64;
extern(native) function perf_n(): u64;
extern(native) function perf_rounds(): u64;
extern(native) function perf_width(): u64;
extern(native) function perf_hint(): u64;
extern(native) function perf_now(): u64;
extern(native) function perf_peak(): u64;
extern(native) function perf_opaque(read address: usize): void;
extern(native) function perf_fail(): void;
function u(v: u64): usize { return try try_cast<usize>(v) else { testing.assert(false); return 0; }; }
function z(v: usize): u64 { return try try_cast<u64>(v) else { testing.assert(false); return 0; }; }
trusted function expose<T>(write value: T): void { perf_opaque(address_of(value)); }
function expose_buffer<T>(write a: array.Array<T>): void {
 let write data=a.slice_mut(); if(data.len()>0) {expose(write data[0]);}
}
function report(sum: u64, elapsed: u64, allocs: u64, frees: u64): void {
 print("checksum="); print(sum); print(" ns="); print(elapsed);
 print(" allocs="); print(allocs); print(" frees="); print(frees);
 print(" rss="); println(perf_peak());
}
'''


def records(w):
    zero = ', '.join('0' for _ in range(w))
    return f'''
struct Record{w} {{ words: [u64; {w}], }}
function make{w}(i: usize, distinct: bool): Record{w} {{
 let a: [u64; {w}] = [{zero}];
 let j: usize = 0;
 while (j < {w}) {{
  if (distinct) {{ a[j] = z((i + j) % 251); }} else {{ a[j] = z(i % 251); }}
  j = j + 1;
 }}
 return Record{w}(a);
}}
function direct{w}(read a: Slice<Record{w}>, i: usize): Record{w} {{ return a[i]; }}
function optional{w}(read a: Slice<Record{w}>, i: usize): Record{w}? {{
 if (i >= a.len()) {{ return none; }} return a[i];
}}
function result{w}(read a: Slice<Record{w}>, i: usize): Result<Record{w}, i32> {{
 if (i >= a.len()) {{ return Err(1); }} return Ok(a[i]);
}}
function records{w}(kind: usize, n: usize, rounds: usize): void {{
 let a = array.Array<Record{w}>.with_capacity(n);
 let i: usize = 0; while (i < n) {{ a.push(make{w}(i, true)); i = i + 1; }}
 {{ let data = a.slice();
  match(optional{w}(data,n)) {{ none => {{}}, some(_) => {{testing.assert(false);}}, }}
  match(result{w}(data,n)) {{ Err(_) => {{}}, Ok(_) => {{testing.assert(false);}}, }}
 }}
 let c = mem.alloc_count(); let f = mem.free_count(); let t = perf_now();
 let r: usize = 0;
 while (r < rounds) {{
  {{ let write data = a.slice_mut(); if(data.len()>0) {{expose(write data[0]);}} i = 0;
   while (i < n) {{
    let v: Record{w};
    if(kind==6) {{v=direct{w}(data,i);}}
    else if (kind == 7) {{ match(optional{w}(data, i)) {{ some(x) => {{ v = x; }}, none => {{ testing.assert(false); v=make{w}(0,false); }}, }} }}
    else {{ match(result{w}(data, i)) {{ Ok(x) => {{ v = x; }}, Err(_) => {{ testing.assert(false); v=make{w}(0,false); }}, }} }}
    v.words[0] = v.words[0] + 1; data[i] = v; i = i + 1;
   }}
  }} r = r + 1;
 }}
 {{let write data=a.slice_mut(); if(data.len()>0) {{expose(write data[0]);}}}}
 let sum: u64 = 0; {{ let data = a.slice(); i = 0;
  while(i < n) {{ let j: usize = 0; while(j < {w}) {{ sum = sum + data[i].words[j]; j = j + 1; }} i = i + 1; }}
 }}
 let elapsed = perf_now() - t;
 {{let data=a.slice(); i=0; while(i<n) {{let j:usize=0; while(j<{w}) {{
  let expected=z((i+j)%251); if(j==0) {{expected=expected+z(rounds);}}
  testing.assert_eq(data[i].words[j],expected); j=j+1;
 }} i=i+1;}}}}
 report(sum, elapsed, mem.alloc_count()-c, mem.free_count()-f);
}}
function growth{w}(kind: usize, n: usize, rounds: usize): void {{
 let c = mem.alloc_count(); let f = mem.free_count(); let t = perf_now(); let sum: u64 = 0;
 let r: usize = 0; while(r < rounds) {{
  {{ let cap: usize = 0; if(kind == 10) {{ cap = n; }} if(kind == 11) {{ cap = n / 8; }}
   let a = array.Array<Record{w}>.with_capacity(cap);
   let i: usize = 0; while(i < n) {{ a.push(make{w}(i, false)); i = i + 1; }}
   {{ expose_buffer(write a); let data = a.slice(); i = 0;
    while(i < n) {{ let j: usize = 0; while(j < {w}) {{ sum = sum + data[i].words[j]; j = j + 1; }} i = i + 1; }}
   }}
  }} r = r + 1;
 }}
 report(sum, perf_now()-t, mem.alloc_count()-c, mem.free_count()-f);
}}
'''


def generate():
    text = HEADER + '\n'.join(records(w) for w in (1, 2, 8, 32, 128))
    text += (HERE / 'kernels.tn').read_text(encoding='utf-8')
    (HERE / 'bench.tn').write_text(text, encoding='utf-8')
    (HERE / 'graph.tn').write_text(HEADER + (HERE / 'graph_kernel.tn').read_text(encoding='utf-8'), encoding='utf-8')


if __name__ == '__main__':
    generate()
