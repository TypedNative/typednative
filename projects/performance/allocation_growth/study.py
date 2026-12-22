"""Isolate buffer growth from returned fixed-array temporaries; no compiler edits."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import re
import statistics
import sys

HERE=Path(__file__).resolve().parent
PROJECT=HERE.parent
sys.path.insert(0,str(PROJECT))
from run import ROOT, Case, command, environment, parse, validate, percentile, source_hashes
from generate_tn import HEADER

VARIANTS=['named_return','literal_return','inline_push','fill_reuse','scalar_return']


def source_width(w):
    zeros=', '.join('0' for _ in range(w))
    values=', '.join('value' for _ in range(w))
    fields=' '.join(f'f{j}:u64,' for j in range(w))
    scalar_sum=''.join(f'sum=sum+data[i].f{j};' for j in range(w))
    scalar_check=''.join(f'testing.assert_eq(data[i].f{j},z(i%251));' for j in range(w))
    return f'''
struct Row{w} {{ words:[u64;{w}], }}
struct Scalar{w} {{ {fields} }}
function named{w}(i:usize):Row{w} {{
 let words:[u64;{w}]=[{zeros}]; let j:usize=0;
 while(j<{w}) {{words[j]=z(i%251);j=j+1;}}
 return Row{w}(words);
}}
function literal{w}(i:usize):Row{w} {{let value=z(i%251);return Row{w}([{values}]);}}
function scalar{w}(i:usize):Scalar{w} {{let value=z(i%251);let row=Scalar{w}({values});return row;}}
function fill{w}(write row:Row{w},value:u64):void {{let j:usize=0;while(j<{w}) {{row.words[j]=value;j=j+1;}}}}
function grow{w}(kind:usize,n:usize,rounds:usize,variant:usize,verify:bool):void {{
 let c=mem.alloc_count();let f=mem.free_count();let start=perf_now();let sum:u64=0;
 let r:usize=0;while(r<rounds) {{
  {{let cap:usize=0;if(kind==10) {{cap=n;}} if(kind==11) {{cap=n/8;}}
   let a=array.Array<Row{w}>.with_capacity(cap);
   if(variant==3) {{
    let row=Row{w}([{zeros}]);let i:usize=0;
    while(i<n) {{fill{w}(write row,z(i%251));a.push(row);i=i+1;}}
   }} else {{
    let i:usize=0;while(i<n) {{
     if(variant==0) {{a.push(named{w}(i));}}
     else if(variant==1) {{a.push(literal{w}(i));}}
     else {{let value=z(i%251);a.push(Row{w}([{values}]));}}
     i=i+1;
    }}
   }}
   expose_buffer(write a);
   {{let data=a.slice();let i:usize=0;while(i<n) {{let j:usize=0;while(j<{w}) {{sum=sum+data[i].words[j];j=j+1;}}i=i+1;}}}}
   if(verify) {{let data=a.slice();let i:usize=0;while(i<n) {{let j:usize=0;
    while(j<{w}) {{testing.assert_eq(data[i].words[j],z(i%251));j=j+1;}}i=i+1;
   }}}}
  }} r=r+1;
 }} report(sum,perf_now()-start,mem.alloc_count()-c,mem.free_count()-f);
}}
function scalar_growth{w}(kind:usize,n:usize,rounds:usize,verify:bool):void {{
 let c=mem.alloc_count();let f=mem.free_count();let start=perf_now();let sum:u64=0;
 let r:usize=0;while(r<rounds) {{
  {{let cap:usize=0;if(kind==10) {{cap=n;}}if(kind==11) {{cap=n/8;}}
   let a=array.Array<Scalar{w}>.with_capacity(cap);let i:usize=0;
   while(i<n) {{a.push(scalar{w}(i));i=i+1;}}expose_buffer(write a);
   {{let data=a.slice();i=0;while(i<n) {{{scalar_sum}i=i+1;}}}}
   if(verify) {{let data=a.slice();i=0;while(i<n) {{{scalar_check}i=i+1;}}}}
  }}r=r+1;
 }}report(sum,perf_now()-start,mem.alloc_count()-c,mem.free_count()-f);
}}
'''


MAIN='''function main():void {
 let kind=u(perf_case());let n=u(perf_n());let rounds=u(perf_rounds());let width=u(perf_width());
 let hint=u(perf_hint());let variant=hint%10;let verify=hint>=10;
 testing.assert(variant<=4);testing.assert(kind>=9 && kind<=11);
 if(width==1) {if(variant==4) {scalar_growth1(kind,n,rounds,verify);}else {grow1(kind,n,rounds,variant,verify);}}
 else {testing.assert_eq(width,8);if(variant==4) {scalar_growth8(kind,n,rounds,verify);}else {grow8(kind,n,rounds,variant,verify);}}
}
'''


def generate():
    text=HEADER+source_width(1)+source_width(8)+MAIN
    (HERE/'variants.tn').write_text(text,encoding='utf-8')
    return text


def build(args,out):
    text=generate();obj=out/'support.obj'
    command(['clang','-O2','-D_CRT_SECURE_NO_WARNINGS','-c',PROJECT/'support.c','-o',obj])
    bins={}
    for opt,counted in [(0,True),(2,False),(2,True)]:
        src=HERE/'variants.tn'
        if not counted:
            src=out/'stock_variants.tn'
            src.write_text('function stock_count():u64 {return 0;}\n'+text.replace('mem.alloc_count()','stock_count()').replace('mem.free_count()','stock_count()'),encoding='utf-8')
        for mode in ['gc','no_gc']:
            tag=f'{mode}_O{opt}'+('_counted' if counted else '')
            exe=out/f'{tag}.exe'
            cmd=[args.tn,'build',f'-O{opt}','--backend','llvm',src,'--link',obj,'-o',exe]
            if mode=='no_gc':cmd.append('--no-gc')
            if opt==2 and counted:cmd.append('--emit-llvm')
            output=command(cmd,out/f'{tag}_build.log')
            if opt==2 and counted:(out/f'{mode}.ll').write_text(output,encoding='utf-8')
            bins[tag]=str(exe)
    # Capacity baselines use the already validated C/Rust binaries, with hashes.
    native=json.loads((PROJECT/'target/generic_final/binaries.json').read_text())
    assert native['sources']==source_hashes(),'parent benchmark sources changed; rebuild its baseline first'
    for language in ['c','rust']:
        bins[language]=native['binaries'][language+'-O2']
        bins[language+'_counted']=native['binaries'][language+'-O2-counted']
    (out/'binaries.json').write_text(json.dumps(bins,indent=2))
    (out/'build_hashes.json').write_text(json.dumps(build_hashes(args),indent=2))
    return bins


def build_hashes(args):
    return {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in
            [HERE/'study.py',HERE/'variants.tn',PROJECT/'support.c',args.tn]}


def case(w,kind,hint,n=20000,rounds=8):
    return Case(f'w{w}_{kind}_{hint}',kind,n,rounds,w,hint)


def execute(exe,c):
    try:output=command([exe],env=environment(c))
    except Exception as error:raise RuntimeError(f'{c}: {error}') from error
    result=parse(output);validate(c,result);result['stdout']=output
    return result


def buffer_model(n,kind):
    """TN payload blocks: capacity-zero allocation is real; growth starts at 4."""
    cap=0 if kind==9 else n if kind==10 else n//8
    capacities=[cap];copies=0
    for length in range(n):
        if length==cap:
            copies+=length
            fresh=max(4,cap)
            while fresh<length+1:fresh*=2
            capacities.append(fresh);cap=fresh
    return {'capacities':capacities,'blocks':len(capacities),'relocated_elements_upper':copies,
            'payload_elements_requested':sum(capacities),'final_capacity':cap}


def self_test():
    assert buffer_model(20000,9)['blocks']==15
    assert buffer_model(20000,10)['blocks']==1
    assert buffer_model(20000,11)['blocks']==4
    assert buffer_model(20000,9)['relocated_elements_upper']==32764
    assert buffer_model(0,9)['blocks']==1


def verify(bins,out):
    rows=[]
    for w in [1,8]:
        for kind in [9,10,11]:
            for variant in range(5):
                for n in [0,1,4,5,17,1000,5000,20000]:
                    c=case(w,kind,variant+10,n,1)
                    for opt in [0,2]:
                        for mode in ['gc','no_gc']:
                            value=execute(bins[f'{mode}_O{opt}_counted'],c)
                            if mode=='no_gc':assert value['allocs']==value['frees'],(c,value)
                            if variant==0:assert value['allocs']==n+buffer_model(n,kind)['blocks'],(c,value)
                            rows.append({'case':c.__dict__,'mode':mode,'opt':opt,'allocs':value['allocs'],'frees':value['frees']})
    (out/'verification.json').write_text(json.dumps(rows,indent=2))
    print(f'verified {len(rows)} full-field boundary/count runs',flush=True)


def summary(rows):
    times=[x['ns']/1e6 for x in rows]
    return {'median_ms':statistics.median(times),'p95_ms':percentile(times,.95),'min_ms':min(times),'max_ms':max(times),
            'rss_mib':statistics.median(x['rss'] for x in rows)/1048576}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tn',type=Path,default=ROOT/'reports/ecs-implementation/tn-final.exe')
    parser.add_argument('--out',type=Path,default=HERE/'target')
    parser.add_argument('--repeat',type=int,default=21)
    parser.add_argument('--skip-build',action='store_true')
    parser.add_argument('--verify-only',action='store_true')
    parser.add_argument('--self-test',action='store_true')
    args=parser.parse_args();self_test()
    if args.repeat<1:parser.error('--repeat must be positive')
    if args.self_test:return
    args.tn=args.tn.resolve();out=args.out.resolve();out.mkdir(parents=True,exist_ok=True)
    if args.skip_build:
        assert json.loads((out/'build_hashes.json').read_text())==build_hashes(args),'sources/compiler changed; rebuild'
        bins=json.loads((out/'binaries.json').read_text())
    else:bins=build(args,out)
    verify(bins,out)
    if args.verify_only:return
    data={'method':{'repeat':args.repeat,'warmups':2,'note':'O2 generic CPU. Stock timings; separate counted runs. Full-field verification enabled only in separate runs. Scalar-fields variant changes indexed representation, a diagnostic control.',
          'compiler_sha256':hashlib.sha256(args.tn.read_bytes()).hexdigest(),
          'source_sha256':hashlib.sha256((HERE/'variants.tn').read_bytes()).hexdigest(),
          'binary_sha256':{k:hashlib.sha256(Path(v).read_bytes()).hexdigest() for k,v in bins.items()}},'cases':{}}
    rng=random.Random(20261126)
    for w in [1,8]:
        for kind in [9,10,11]:
            variants={f'{mode}_{v}':(bins[f'{mode}_O2'],case(w,kind,i)) for i,v in enumerate(VARIANTS) for mode in ['gc','no_gc']}
            variants.update({language:(bins[language],case(w,kind,0)) for language in ['c','rust']})
            rows={v:[] for v in variants}
            for i in range(args.repeat+2):
                order=list(rows);rng.shuffle(order)
                for name in order:
                    exe,c=variants[name];value=execute(exe,c)
                    if i>=2:rows[name].append(value)
            key=f'{w*8}_bytes_'+{9:'none',10:'exact',11:'small'}[kind]
            data['cases'][key]={'config':case(w,kind,0).__dict__,'buffer_model':buffer_model(20000,kind),'samples':rows,'summary':{k:summary(v) for k,v in rows.items()}}
            (out/'results.json').write_text(json.dumps(data,indent=2),encoding='utf-8')
            print(key,{k:round(summary(v)['median_ms'],3) for k,v in rows.items()},flush=True)
    for key,row in data['cases'].items():
        c=Case(**row['config']);counts={}
        for i,v in enumerate(VARIANTS):
            for mode in ['gc','no_gc']:
                values=[execute(bins[f'{mode}_O2_counted'],case(c.width,c.kind,i)) for _ in range(3)]
                if mode=='no_gc':assert all(x['allocs']==x['frees'] for x in values)
                counts[mode+'_'+v]=values
        for language in ['c','rust']:
            counts[language]=[execute(bins[language+'_counted'],c) for _ in range(3)]
        row['allocation_diagnostics']=counts
    (out/'results.json').write_text(json.dumps(data,indent=2),encoding='utf-8')
    print('DONE: paired stock timings, counts and full-field controls',flush=True)


if __name__=='__main__':main()
