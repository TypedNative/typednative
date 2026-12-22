"""Isolated LLVM range-guard experiment; production compiler/runtime unchanged."""
import hashlib
import json
from pathlib import Path
import random
import subprocess
from run import HERE,ROOT,command,execute,summarize,sources

GUARD='''
define internal void @tn_research_range(i64 %index, i64 %count, i64 %len) alwaysinline {
entry:
  %a = icmp sge i64 %index, 0
  %b = icmp sge i64 %count, 0
  %c = icmp sge i64 %len, 0
  %d = and i1 %a, %b
  %e = and i1 %d, %c
  %f = icmp ule i64 %index, %len
  %remaining = sub i64 %len, %index
  %g = icmp ule i64 %count, %remaining
  %h = and i1 %e, %f
  %ok = and i1 %h, %g
  br i1 %ok, label %done, label %bad
bad:
  ; This constant call always aborts with the original diagnostic, without
  ; computing index+count in signed C arithmetic on a failing request.
  call void @tn_bounds_check_range(i64 -1, i64 0, i64 0)
  unreachable
done:
  ret void
}
'''
WRAPPER='''
declare void @tn_bounds_check_range(i64,i64,i64)
define void @probe_guard(i64 %i,i64 %c,i64 %n) {
 call void @tn_research_range(i64 %i,i64 %c,i64 %n)
 ret void
}
'''
CHECKS='''
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
extern void probe_guard(int64_t,int64_t,int64_t);
int main(int argc,char**argv){
 if(argc!=2)return 2;
 int k=atoi(argv[1]);
 if(k==0){probe_guard(0,0,0);probe_guard(0,4,4);probe_guard(3,1,4);probe_guard(4,0,4);puts("accepted");return 0;}
 if(k==1)probe_guard(-1,1,4);
 if(k==2)probe_guard(0,-1,4);
 if(k==3)probe_guard(0,0,-1);
 if(k==4)probe_guard(1,4,4);
 if(k==5)probe_guard(INT64_MAX,2,INT64_MAX);
 if(k==6)probe_guard(4,1,4);
 fputs("guard failed to reject\\n",stderr);return 91;
}
'''


def main():
    out=HERE/'target/bounds';out.mkdir(parents=True,exist_ok=True)
    base=HERE/'target/final';manifest=json.loads((base/'manifest.json').read_text())
    assert manifest['sources']==sources()
    assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in manifest['hashes'].items())
    libs=list((ROOT/'target/final-gates/debug/deps').glob('libcodegen_llvm*.rlib'));assert libs
    lib=max(libs,key=lambda p:p.stat().st_mtime)
    dumper=out/'dump.rs';dump=out/'dump.exe'
    dumper.write_text('fn main(){let n=std::env::args().any(|a|a=="no_gc");print!("{}",codegen_llvm::runtime_source_variant(n,false));}',encoding='utf-8')
    command(['rustc','--edition=2021',dumper,'--extern',f'codegen_llvm={lib}','-L',f'dependency={lib.parent}','-o',dump])
    bins={}
    for mode in ['tn_gc','tn_no_gc']:
        runtime=out/f'runtime_{mode}.c';runtime.write_text(command([dump,*(['no_gc'] if mode=='tn_no_gc' else [])]),encoding='utf-8')
        obj=out/f'runtime_{mode}.obj'
        command(['clang','-O2','-march=native','-ffp-contract=off','-fno-slp-vectorize','-c',runtime,'-o',obj])
        ir=(base/f'native_O2_{mode}.ll').read_text()
        assert ir.count('call void @tn_bounds_check_range(')==6
        edited=ir.replace('call void @tn_bounds_check_range(','call void @tn_research_range(')+GUARD
        for shape,source in [('stock',ir),('inline',edited)]:
            key=f'{mode}_{shape}';ll=out/f'{key}.ll';ll.write_text(source,encoding='utf-8')
            exe=out/f'{key}.exe'
            flags=['-O2','-march=native','-ffp-contract=off','-fno-slp-vectorize','-Wno-override-module']
            command(['clang',*flags,ll,obj,base/'support.obj','-o',exe],out/f'{key}-build.log')
            command(['clang',*flags,'-S',ll,'-o',out/f'{key}.s'])
            bins[key]=str(exe)
    unit=out/'unit.ll';unit.write_text(WRAPPER+GUARD,encoding='utf-8')
    c=out/'checks.c';c.write_text(CHECKS,encoding='utf-8');exe=out/'checks.exe'
    command(['clang','-O2','-Wno-override-module',unit,c,out/'runtime_tn_no_gc.obj','-o',exe])
    assert command([exe,'0']).strip()=='accepted'
    controls=[]
    for k in range(1,7):
        p=subprocess.run([str(exe),str(k)],capture_output=True,text=True,timeout=10)
        assert p.returncode!=0 and 'index out of bounds' in p.stderr,(k,p.returncode,p.stderr)
        controls.append({'case':k,'exit':p.returncode,'stderr':p.stderr})
    wrong=out/'wrong.ll';wrong.write_text(WRAPPER+GUARD.replace('br i1 %ok','br i1 true'),encoding='utf-8')
    bad=out/'wrong.exe';command(['clang','-O2','-Wno-override-module',wrong,c,out/'runtime_tn_no_gc.obj','-o',bad])
    p=subprocess.run([str(bad),'6'],capture_output=True,text=True,timeout=10)
    assert p.returncode==91 and 'guard failed to reject' in p.stderr
    (out/'controls.json').write_text(json.dumps({'invalid_inputs':controls,'disabled_guard_exit':p.returncode,'valid_checks':4},indent=2))
    checks=[]
    for key,exe in bins.items():
        for kind in [5,6,7]:
            for n in [0,1,3,4,7,8,9,17,257]:checks.append({'key':key,'kind':kind,'n':n,**execute(exe,kind,n,3)})
    (out/'verification.json').write_text(json.dumps(checks,indent=2))
    files=[Path(__file__),*out.glob('*.c'),*out.glob('*.ll'),*out.glob('*.s'),*out.glob('*.exe')]
    hashes={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in files}
    (out/'manifest.json').write_text(json.dumps({'sources':sources(),'hashes':hashes},indent=2))
    data={'method':{'repeat':21,'warmups':2,'note':'native O2, strict FP, SLP disabled; stock/inline relink same original runtime object. Only six range-check call sites replaced; scalar control unaffected. Not a compiler implementation.'},'cases':{}}
    rng=random.Random(20261126)
    for kind in [5,6,7]:
        for size,n,rounds in [('cache',256,2048),('stream',65536,32)]:
            rows={key:[] for key in bins}
            for i in range(23):
                order=list(bins);rng.shuffle(order)
                for key in order:
                    value=execute(bins[key],kind,n,rounds)
                    if i>=2:rows[key].append(value)
            key=f'{kind}_{size}';data['cases'][key]={'kind':kind,'n':n,'rounds':rounds,'samples':rows,'summary':{k:summarize(v) for k,v in rows.items()}}
            (out/'results.json').write_text(json.dumps(data,indent=2))
            print(key,{k:round(summarize(v)['median_ms'],4) for k,v in rows.items()},flush=True)
    assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in hashes.items())
    print('DONE: isolated bounds experiment; 504 stock samples;',len(checks),'boundary checks; 6 invalid-input rejections and disabled-guard control',flush=True)


if __name__=='__main__':main()
