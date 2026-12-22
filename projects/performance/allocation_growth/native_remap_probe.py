"""Isolated native-remap experiment; never edits the production runtime."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import sys

from study import HERE, PROJECT, ROOT, case, execute, command, environment, summary, buffer_model
from run import Case
from run import execute as execute_general

NATIVE='''
#ifndef TN_RESEARCH_REALLOC
#define TN_RESEARCH_REALLOC realloc
#endif
#ifdef TN_RESEARCH_OBSERVE
static uint64_t research_calls, research_successes, research_inplace, research_fallbacks;
static void tn_research_report(void) {
 printf("native_remap {\\"calls\\":%llu,\\"successes\\":%llu,\\"in_place\\":%llu,\\"fallbacks\\":%llu}\\n",
  (unsigned long long)research_calls,(unsigned long long)research_successes,
  (unsigned long long)research_inplace,(unsigned long long)research_fallbacks);
}
#endif
void* tn_system_realloc(void* p, uint64_t old_size, uint64_t new_size, uint64_t align) {
 size_t oldn=(size_t)(old_size?old_size:1), newn=(size_t)(new_size?new_size:1);
 size_t a=(size_t)(align?align:1);
 if(!p) return tn_system_alloc(new_size,align);
 /* malloc aligns for void*: with a<=sizeof(void*) the payload offset is
    exactly sizeof(void*) before and after realloc. Larger alignments retain
    the original allocate/copy/free path, avoiding an unproven realignment. */
 if(a<=sizeof(void*) && (a&(a-1))==0) {
  if(newn>SIZE_MAX-a-sizeof(void*)) return 0;
  void* base=((void**)p)[-1];
#ifdef TN_RESEARCH_OBSERVE
  uintptr_t old_bits=(uintptr_t)base; research_calls++;
#endif
  void* fresh=TN_RESEARCH_REALLOC(base,newn+a+sizeof(void*));
  if(!fresh) return 0;
  void* payload=(char*)fresh+sizeof(void*);
  ((void**)payload)[-1]=fresh;
#ifdef TN_RESEARCH_OBSERVE
  research_successes++; if((uintptr_t)fresh==old_bits) research_inplace++;
#endif
  return payload;
 }
#ifdef TN_RESEARCH_OBSERVE
 research_fallbacks++;
#endif
 void* fresh=tn_system_alloc(new_size,align);
 if(!fresh) return 0;
 memcpy(fresh,p,oldn<newn?oldn:newn);
 tn_system_free(p,align);
 return fresh;
}
'''

CHECKS='''
#include <stdlib.h>
#include <stdint.h>
#include <assert.h>
static int fail_next;
static void* failing_realloc(void* p,size_t n) {
 if(fail_next) {fail_next=0;return 0;} return realloc(p,n);
}
#define TN_RESEARCH_REALLOC failing_realloc
#define TN_RESEARCH_OBSERVE 1
#include "runtime_native.c"
int main(void) {
 const uint64_t aligns[]={1,2,4,8,16,64,256};
 const uint64_t sizes[]={1,7,64,3,4096,0,131072,13};
 for(size_t a=0;a<sizeof(aligns)/sizeof(*aligns);a++) {
  uint64_t old=0; unsigned char* p=tn_system_alloc(0,aligns[a]); assert(p);
  for(size_t k=0;k<sizeof(sizes)/sizeof(*sizes);k++) {
   uint64_t n=sizes[k]; unsigned char* q=tn_system_realloc(p,old,n,aligns[a]); assert(q);
   assert((uintptr_t)q%aligns[a]==0);
   for(uint64_t j=0;j<(old<n?old:n);j++) assert(q[j]==(unsigned char)(j*17+3));
   for(uint64_t j=0;j<n;j++) q[j]=(unsigned char)(j*17+3);
   p=q; old=n;
  }
  tn_system_free(p,aligns[a]);
 }
 unsigned char* p=tn_system_alloc(64,8); assert(p);
 for(size_t j=0;j<64;j++) p[j]=(unsigned char)(j+1);
 fail_next=1; assert(tn_system_realloc(p,64,4096,8)==0);
 for(size_t j=0;j<64;j++) assert(p[j]==(unsigned char)(j+1));
 assert(tn_system_realloc(p,64,UINT64_MAX,8)==0);
 for(size_t j=0;j<64;j++) assert(p[j]==(unsigned char)(j+1));
 tn_system_free(p,8);
 p=tn_system_realloc(0,0,8,8);assert(p);tn_system_free(p,8);
 puts("native-remap: grow/shrink/zero/alignment/failure checks passed");
 return 0;
}
'''


def prepare(out, cargo_target):
    original=(PROJECT/'target/diagnostics/runtime_stock_no_gc.c').read_text(encoding='utf-8')
    libs=list((cargo_target/'debug/deps').glob('libcodegen_llvm*.rlib'))
    assert libs,'build driver before extracting the current runtime'
    lib=max(libs,key=lambda p:p.stat().st_mtime)
    dumper=out/'dump_runtime.rs'
    dumper.write_text('fn main(){print!("{}",codegen_llvm::runtime_source_variant(true,true));}',encoding='utf-8')
    dump_exe=out/'dump_runtime.exe'
    command(['rustc','--edition=2021',dumper,'--extern',f'codegen_llvm={lib}','-L',f'dependency={lib.parent}','-o',dump_exe])
    current=command([dump_exe])
    repaired=False
    if current!=original:
        # The earlier PowerShell dumper decoded UTF-8 as Windows cp1252. Only
        # accept its exact, reversible repair, never ignore source differences.
        original=original.encode('cp1252').decode('utf-8');repaired=True
    assert current==original,'runtime baseline is stale; rebuild the diagnostic source before measuring'
    (out/'runtime-baseline-check.json').write_text(json.dumps({'exact_match':True,'reversed_utf8_as_cp1252':repaired,
        'current_sha256':hashlib.sha256(current.encode('utf-8')).hexdigest()},indent=2))
    original=original.replace('#define TN_ALLOC_COUNTERS 1\n','',1)
    start=original.index('void* tn_system_realloc(void* p, uint64_t old_size, uint64_t new_size, uint64_t align) {')
    end=original.index('/* The mode default',start)
    native=original[:start]+NATIVE+'\n'+original[end:]
    # Only the observer gets counters/atexit; headline native runtime has none.
    observed='#define TN_RESEARCH_OBSERVE 1\nstatic void tn_research_report(void);\n'+native
    needle='    tn_proc_ready = 1;';assert observed.count(needle)==1
    observed=observed.replace(needle,needle+'\n    atexit(tn_research_report);',1)
    for name,text in [('runtime_stock.c',original),('runtime_native.c',native),('runtime_observed.c',observed)]:
        (out/name).write_text(text,encoding='utf-8')
        command(['clang','-O2','-c',out/name,'-o',out/(Path(name).stem+'.obj')])
    (out/'checks.c').write_text(CHECKS,encoding='utf-8')
    command(['clang','-O2',out/'checks.c','-o',out/'checks.exe'],out/'checks-build.log')
    text=command([out/'checks.exe']);(out/'checks.log').write_text(text)
    # Corrupt preserved data, within the valid new payload: the test must fail.
    bad=native.replace('((void**)payload)[-1]=fresh;','((void**)payload)[-1]=fresh; memset(payload,0,newn);',1)
    (out/'runtime_wrong.c').write_text(bad,encoding='utf-8')
    (out/'wrong.c').write_text(CHECKS.replace('"runtime_native.c"','"runtime_wrong.c"'),encoding='utf-8')
    command(['clang','-O2',out/'wrong.c','-o',out/'wrong.exe'],out/'wrong-build.log')
    p=subprocess.run([str(out/'wrong.exe')],capture_output=True,text=True,creationflags=0x08000000,timeout=10)
    assert p.returncode!=0 and 'assert' in p.stderr.lower()
    (out/'negative.json').write_text(json.dumps({'exit':p.returncode,'control':'zero preserved bytes; assert fails without invalid access'},indent=2))
    print('PASS: isolated native-remap contract checks and negative control',flush=True)


def check_owner_boundary(old, new, out, support):
    """The fixed-array proof must not silently become an owner-return rule."""
    records={}
    for compiler,tn in [('old',old),('new',new)]:
        for mode in ['gc','no_gc']:
            key=compiler+'_'+mode;exe=out/f'owner_{key}.exe'
            cmd=[tn,'build','-O2','--backend','llvm',PROJECT/'bench.tn','--link',support,'-o',exe]
            if mode=='no_gc':cmd.append('--no-gc')
            command(cmd,out/f'owner_{key}-build.log',env={**os.environ,'TN_INCR_DIR':str(out/('owner_cache_'+key))})
            records[key]=[]
            for kind in [15,16]:
                for n in [0,1,17,4096]:
                    c=Case(f'owner_{kind}_{n}',kind,n,3)
                    value=execute_general(exe,c)
                    if mode=='no_gc':assert value['allocs']==value['frees']
                    records[key].append({'kind':kind,'n':n,**value})
    for mode in ['gc','no_gc']:
        before=records['old_'+mode];after=records['new_'+mode]
        assert [(v['checksum'],v['allocs'],v['frees']) for v in before]==[(v['checksum'],v['allocs'],v['frees']) for v in after]
    (out/'owner-boundary.json').write_text(json.dumps(records,indent=2),encoding='utf-8')
    print('PASS: owner factory/caller-storage counts unchanged across compilers',flush=True)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--new-tn',type=Path,default=ROOT/'reports/fixed-array-stack/tn-final.exe')
    parser.add_argument('--out',type=Path,default=HERE/'target/implementation')
    parser.add_argument('--cargo-target',type=Path,default=ROOT/'target/final-gates')
    parser.add_argument('--prepare-only',action='store_true')
    parser.add_argument('--repeat',type=int,default=21)
    args=parser.parse_args();out=args.out.resolve();out.mkdir(parents=True,exist_ok=True)
    if args.repeat<1:parser.error('--repeat must be positive')
    prepare(out,args.cargo_target.resolve())
    if args.prepare_only:return
    args.new_tn=args.new_tn.resolve()
    old=ROOT/'reports/ecs-implementation/tn-final.exe'
    # Preserve the original workload exactly. Stock source removes readers so
    # runtime counter increments cannot perturb the headline comparison.
    text=(HERE/'variants.tn').read_text(encoding='utf-8')
    stock=out/'stock_variants.tn';stock.write_text('function stock_count():u64 {return 0;}\n'+text.replace('mem.alloc_count()','stock_count()').replace('mem.free_count()','stock_count()'),encoding='utf-8')
    support=out/'support.obj';command(['clang','-O2','-D_CRT_SECURE_NO_WARNINGS','-c',PROJECT/'support.c','-o',support])
    bins={};counted={}
    for compiler,tn in [('old',old),('new',args.new_tn)]:
        for mode in ['gc','no_gc']:
            key=compiler+'_'+mode;exe=out/f'{key}.exe'
            build_env={**os.environ,'TN_INCR_DIR':str(out/('cache_'+key))}
            cmd=[tn,'build','-O2','--backend','llvm',stock,'--link',support,'-o',exe]
            if mode=='no_gc':cmd.append('--no-gc')
            if key=='new_no_gc':cmd.append('--emit-llvm')
            ir=command(cmd,out/f'{key}-build.log',env=build_env);bins[key]=str(exe)
            if key=='new_no_gc':(out/'new.ll').write_text(ir,encoding='utf-8')
            target=out/f'{key}_counted.exe'
            cmd=[tn,'build','-O2','--backend','llvm',HERE/'variants.tn','--link',support,'-o',target]
            if mode=='no_gc':cmd.append('--no-gc')
            command(cmd,out/f'{key}-counted-build.log',env=build_env);counted[key]=str(target)
    # A stock relink is the paired control for the isolated runtime mutation.
    # This separates allocator effects from any difference in the relink path.
    for mode in ['stock','native','observed']:
        exe=out/f'new_no_gc_{mode}.exe'
        command(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-Wno-override-module',out/'new.ll',out/f'runtime_{mode}.obj',support,'-o',exe])
        bins['new_no_gc_'+mode]=str(exe)
    for language in ['c','rust']:
        exe=out/f'{language}.exe'
        if language=='c':
            cmd=['clang','-std=c11','-O2','-D_CRT_SECURE_NO_WARNINGS',PROJECT/'bench.c',support,'-o',exe]
        else:
            cmd=['rustc','--edition=2021','-C','opt-level=2','-C','overflow-checks=yes','-C','codegen-units=1',
                 '-C',f'link-arg={support}',PROJECT/'bench.rs','-o',exe]
        command(cmd,out/f'{language}-build.log');bins[language]=str(exe)
    check_owner_boundary(old,args.new_tn,out,support)
    manifest={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in
              [Path(__file__),HERE/'variants.tn',PROJECT/'bench.tn',PROJECT/'bench.c',PROJECT/'bench.rs',PROJECT/'support.c',old,args.new_tn,
               *(out/name for name in ['runtime_stock.c','runtime_native.c','runtime_observed.c']),
               *(Path(p) for p in bins.values()),*(Path(p) for p in counted.values())]}
    (out/'build-hashes.json').write_text(json.dumps(manifest,indent=2),encoding='utf-8')
    checks=[]
    for w in [1,8]:
        for kind in [9,10,11]:
            for n in [0,1,17,20000]:
                for key,exe in bins.items():
                    value=execute(exe,case(w,kind,10,n,1));checks.append({'key':key,'n':n,'w':w,'kind':kind,'checksum':value['checksum']})
    (out/'verification.json').write_text(json.dumps(checks,indent=2))
    data={'method':{'repeat':args.repeat,'warmups':2,'note':'Identical named-return source; new placement plus isolated native-remap runtime copy. Stock timing and separate counts; no production runtime modification.',
          'old_compiler_sha256':hashlib.sha256(old.read_bytes()).hexdigest(),'new_compiler_sha256':hashlib.sha256(args.new_tn.read_bytes()).hexdigest()},'cases':{}}
    rng=random.Random(20261125)
    for w in [1,8]:
        for kind in [9,10,11]:
            c=case(w,kind,0);keys=[k for k in bins if not k.endswith('_observed')];rows={k:[] for k in keys}
            for i in range(args.repeat+2):
                order=keys.copy();rng.shuffle(order)
                for key in order:
                    value=execute(bins[key],c)
                    if i>=2:rows[key].append(value)
            key=f'{w*8}_{kind}';data['cases'][key]={'config':c.__dict__,'samples':rows,'summary':{k:summary(v) for k,v in rows.items()}}
            (out/'results.json').write_text(json.dumps(data,indent=2))
            print(key,{k:round(summary(v)['median_ms'],3) for k,v in rows.items()},flush=True)
    for row in data['cases'].values():
        c=Case(**row['config'])
        row['allocation_diagnostics']={key:[execute(exe,c) for _ in range(3)] for key,exe in counted.items()}
        for key,values in row['allocation_diagnostics'].items():
            expected=(buffer_model(c.n,c.kind)['blocks']+(c.n if key.startswith('old_') else 0))*c.rounds
            assert all(v['allocs']==expected for v in values),(key,c,values,expected)
            if key.endswith('no_gc'):assert all(v['allocs']==v['frees'] for v in values)
        observed=execute(bins['new_no_gc_observed'],c)['stdout']
        row['native_observation']=json.loads(next(line[13:] for line in observed.splitlines() if line.startswith('native_remap ')))
    (out/'results.json').write_text(json.dumps(data,indent=2),encoding='utf-8')
    print('DONE: compiler placement comparison and isolated native-remap investigation',flush=True)


if __name__=='__main__':
    main()
