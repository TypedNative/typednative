"""Matched native-data kernels; setup/audit outside timing, no dependencies."""
import argparse
from functools import lru_cache
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import re
import statistics
import subprocess
import time

HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
NAMES={1:'vec4_axpy',2:'vec3_padded',3:'vec4_dot_ordered',4:'mat4_transform',5:'simd4',6:'simd8',7:'scalar_slice',8:'xyz_packed',9:'explicit_columns',10:'vec4_factory',11:'factory_inline_control'}


def command(args,log=None,env=None,timeout=150):
    p=subprocess.run(list(map(str,args)),cwd=ROOT,env=env,capture_output=True,text=True,encoding='utf-8',errors='replace',timeout=timeout)
    if log:Path(log).write_text(p.stdout+p.stderr,encoding='utf-8')
    if p.returncode:raise RuntimeError(f'exit {p.returncode}: {args}\n{p.stdout[-1500:]}\n{p.stderr[-3000:]}')
    return p.stdout


def env(kind,n,rounds):
    return {**os.environ,'PERF_CASE':str(kind),'PERF_N':str(n),'PERF_ROUNDS':str(rounds)}


@lru_cache(maxsize=256)
def oracle(kind,n):
    # Integer numerators in eighths; all fixture operations are exact binary
    # fractions and stay within f32's exact-integer range. No shared kernel code.
    total=0
    for i in range(n):
        a=[(i*5+j*3)%97 for j in range(4)]
        b=[(i*5+(j+4)*3)%97 for j in range(4)]
        if kind==3:total+=sum(x*y for x,y in zip(a,b))
        elif kind in (4,9):total+=sum(a)*14 # column sums 1.75, times 8
        else:
            lanes=1 if kind in (5,6,7) else 3 if kind in (2,8) else 4
            total+=sum(4*a[j]+8*b[j] for j in range(lanes))
    return total


def execute(exe,kind,n,rounds):
    output=command([exe],env=env(kind,n,rounds))
    match=re.fullmatch(r'checksum=(\d+) ns=(\d+) allocs=(\d+) frees=(\d+)\s*',output)
    assert match,output
    result=dict(zip(['checksum','ns','allocs','frees'],map(int,match.groups())))
    expected=oracle(kind,n)
    assert result['checksum']==expected,(exe,kind,n,result,expected)
    return result


def summarize(rows):
    a=sorted(r['ns']/1e6 for r in rows)
    return {'median_ms':statistics.median(a),'min_ms':a[0],'max_ms':a[-1],'p95_ms':a[min(len(a)-1,int(.95*len(a)))]}


def sources():
    paths=[HERE/'bench.tn',HERE/'bench.c',HERE/'bench.rs',HERE/'support.c',HERE/'run.py',HERE.parent/'support.c']
    return {str(p.relative_to(ROOT)):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}


def build(args,out):
    bins={};counter={};support=out/'support.obj'
    command(['clang','-O2','-ffp-contract=off','-D_CRT_SECURE_NO_WARNINGS','-c',HERE/'support.c','-o',support],out/'support-build.log')
    stock=out/'stock.tn'
    stock.write_text('function stock_count():u64{return 0;}\n'+(HERE/'bench.tn').read_text().replace('mem.alloc_count()','stock_count()').replace('mem.free_count()','stock_count()'),encoding='utf-8')
    for profile,opt in [('generic',0),('generic',2),('native',2)]:
        tag=f'{profile}_O{opt}';bins[tag]={}
        for language in ['c','rust','tn_gc','tn_no_gc']:
            key=f'{tag}_{language}';exe=out/f'{key}.exe'
            native=profile=='native'
            if language=='c':
                cmd=['clang','-std=c11',f'-O{opt}','-ffp-contract=off','-Wall','-Wextra','-Werror','-D_CRT_SECURE_NO_WARNINGS',HERE/'bench.c',support,'-o',exe]
                if native:cmd+=['-march=native']
            elif language=='rust':
                cmd=['rustc','--edition=2021','-C',f'opt-level={opt}','-C','overflow-checks=yes','-C','codegen-units=1','-C',f'link-arg={support}',HERE/'bench.rs','-o',exe]
                if native:cmd+=['-C','target-cpu=native']
            else:
                cmd=[args.tn,'build','--backend','llvm',f'-O{opt}',stock,'--link',support,'-o',exe]
                if language=='tn_no_gc':cmd+=['--no-gc']
                if native:cmd+=['--target-cpu','native']
                if opt==2:cmd+=['--emit-llvm','--emit-loops']
            output=command(cmd,out/f'{key}-build.log')
            if language.startswith('tn') and opt==2:
                # Both dumps share stdout; separate at the observed module marker.
                marker="; ModuleID = 'typednative'"
                assert output.count(marker)==1
                loops,ir=output.split(marker,1)
                (out/f'{key}.loops').write_text(loops,encoding='utf-8')
                (out/f'{key}.ll').write_text(marker+ir,encoding='utf-8')
                command(['clang','-S','-O2','-ffp-contract=off','-fno-slp-vectorize','-Wno-override-module',*( ['-march=native'] if native else []),out/f'{key}.ll','-o',out/f'{key}.s'],out/f'{key}-asm.log')
            elif opt==2:
                asm_cmd=cmd.copy()
                if language=='c':asm_cmd.remove(support);asm_cmd.insert(1,'-S')
                else:asm_cmd+=['--emit','asm']
                asm_cmd[asm_cmd.index('-o')+1]=out/f'{key}.s'
                command(asm_cmd,out/f'{key}-asm.log')
            bins[tag][language]=str(exe)
            print('built',key,flush=True)
        if opt==2:
            counter[profile]={}
            for language in ['tn_gc','tn_no_gc']:
                key=f'{profile}_{language}_counted';exe=out/f'{key}.exe'
                cmd=[args.tn,'build','--backend','llvm','-O2',HERE/'bench.tn','--link',support,'-o',exe]
                if language=='tn_no_gc':cmd+=['--no-gc']
                if native:cmd+=['--target-cpu','native']
                command(cmd,out/f'{key}-build.log');counter[profile][language]=str(exe)
    wrong=out/'wrong.exe'
    command(['clang','-O2','-ffp-contract=off','-DNATIVE_WRONG','-D_CRT_SECURE_NO_WARNINGS',HERE/'bench.c',support,'-o',wrong])
    p=subprocess.run([str(wrong)],env=env(7,17,3),capture_output=True,text=True,timeout=10)
    assert p.returncode!=0 and 'native field mismatch' in p.stderr
    (out/'negative.json').write_text(json.dumps({'exit':p.returncode,'stderr':p.stderr,'control':'sum-preserving output[0]+=1, output[1]-=1; per-field comparison rejects'},indent=2))
    return bins,counter


def self_test():
    assert oracle(1,1)==600
    assert oracle(3,1)==342
    assert oracle(4,1)==252
    assert oracle(5,1)==96
    assert oracle(2,1)==oracle(8,1)
    assert oracle(1,17)==oracle(10,17)
    assert oracle(4,17)==oracle(9,17)
    for n in [0,1,3,4,7,8,9,17,257]:assert oracle(5,n)==oracle(6,n)==oracle(7,n)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--tn',type=Path,default=ROOT/'reports/native-data/tn.exe')
    p.add_argument('--out',type=Path,default=HERE/'target/final')
    p.add_argument('--repeat',type=int,default=21)
    p.add_argument('--skip-build',action='store_true')
    p.add_argument('--verify-only',action='store_true')
    p.add_argument('--self-test',action='store_true')
    args=p.parse_args();self_test()
    if args.self_test:print('PASS: independent numerator oracle');return
    assert args.repeat>0
    args.tn=args.tn.resolve();out=args.out.resolve();out.mkdir(parents=True,exist_ok=True)
    manifest=out/'manifest.json';tn_hash=hashlib.sha256(args.tn.read_bytes()).hexdigest()
    if args.skip_build:
        m=json.loads(manifest.read_text());assert m['sources']==sources() and m['compiler']==tn_hash
        bins=m['bins'];counter=m['counter']
        assert all(hashlib.sha256(Path(path).read_bytes()).hexdigest()==digest for path,digest in m['hashes'].items())
    else:
        bins,counter=build(args,out)
        files=[Path(path) for table in [*bins.values(),*counter.values()] for path in table.values()]
        files+=[*out.glob('*.ll'),*out.glob('*.s'),out/'support.obj',out/'stock.tn']
        manifest.write_text(json.dumps({'sources':sources(),'compiler':tn_hash,'bins':bins,'counter':counter,
            'hashes':{str(path):hashlib.sha256(path.read_bytes()).hexdigest() for path in files}},indent=2))
    checks=[]
    for tag,table in bins.items():
        for kind in NAMES:
            for n in [0,1,3,4,7,8,9,17,257]:
                for language,exe in table.items():
                    r=execute(exe,kind,n,3);checks.append({'tag':tag,'case':kind,'n':n,'language':language,**r})
    (out/'verification.json').write_text(json.dumps(checks,indent=2))
    print('PASS:',len(checks),'boundary/value checks',flush=True)
    if args.verify_only:return
    m=json.loads(manifest.read_text())
    data={'method':{'repeat':args.repeat,'warmups':2,'platform':platform.platform(),'cpu':platform.processor(),
          'compiler':tn_hash,'sources':sources(),'clang':command(['clang','--version']),'rustc':command(['rustc','-vV']),
          'note':'strict FP, O2, no LTO; native adds CPU features only. C/Rust SIMD uses stable x86 intrinsics. TN safety checks preserved. Setup and full-field verification outside timing. Randomized fresh processes; no overlapping builds or observers.'},'cases':{}}
    rng=random.Random(20261126)
    for profile in ['generic','native']:
        table=bins[profile+'_O2']
        for kind,name in NAMES.items():
            for size,n,rounds in [('cache',256,2048),('stream',65536,32)]:
                # Bound the deliberately allocation-heavy return factory.
                if kind in (10,11):rounds=64 if size=='cache' else 4
                rows={language:[] for language in table}
                for i in range(args.repeat+2):
                    order=list(table);rng.shuffle(order)
                    for language in order:
                        r=execute(table[language],kind,n,rounds)
                        if i>=2:rows[language].append(r)
                key=f'{profile}_{name}_{size}';data['cases'][key]={'profile':profile,'kind':kind,'name':name,'size':size,'n':n,'rounds':rounds,'samples':rows,'summary':{language:summarize(v) for language,v in rows.items()}}
                (out/'results.json').write_text(json.dumps(data,indent=2))
                print(key,{language:round(summarize(v)['median_ms'],4) for language,v in rows.items()},flush=True)
    diagnostics=[]
    for profile,table in counter.items():
        for kind in NAMES:
            for n in [0,17,257]:
                for language,exe in table.items():
                    r=execute(exe,kind,n,3)
                    if language=='tn_no_gc':assert r['allocs']==r['frees']
                    # Current storage rule predicts one owned vec4 block per
                    # factory return. Any deviation fails instead of hiding it.
                    assert r['allocs']==(n*3 if kind==10 else 0),(kind,n,language,r)
                    diagnostics.append({'profile':profile,'case':kind,'n':n,'language':language,**r})
    (out/'allocation-diagnostics.json').write_text(json.dumps(diagnostics,indent=2))
    assert m['sources']==sources() and m['compiler']==hashlib.sha256(args.tn.read_bytes()).hexdigest()
    assert all(hashlib.sha256(Path(path).read_bytes()).hexdigest()==digest for path,digest in m['hashes'].items())
    data['allocation_diagnostics']=diagnostics
    (out/'results.json').write_text(json.dumps(data,indent=2))
    print('DONE:',sum(len(v) for row in data['cases'].values() for v in row['samples'].values()),'stock samples;',len(checks),'boundary checks;',len(diagnostics),'separate counted executions; hashes unchanged',flush=True)


if __name__=='__main__':main()
