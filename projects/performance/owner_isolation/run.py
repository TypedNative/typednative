"""2x2 owner experiment: immutable builds, separate oracles, balanced batches."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import subprocess

from prepare import HERE, prepare

ROOT = HERE.parents[2]
REPORT = ROOT/'reports/owner-isolation'
NAMES = ('none','drop','owner','both')
SIZES = (0,1,17,512,4096)
FLAGS = ['-O2','-ffp-contract=off','-fno-slp-vectorize','-Wno-override-module']


def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def command(cmd, log, env=None, expected=0):
    p = subprocess.run([str(x) for x in cmd],cwd=ROOT,env=env,capture_output=True,text=True,timeout=600)
    log.write_text(p.stdout+p.stderr,encoding='utf-8')
    log.with_suffix(log.suffix+'.exit').write_text(str(p.returncode),encoding='utf-8')
    if p.returncode != expected:
        raise RuntimeError(f'Exit{p.returncode}, expected{expected}: {log}')
    return p.stdout+p.stderr


def oracle(n,r,policy):
    if policy in (3,5): return r
    if policy == 4: return r*(r-1)//2
    return (68*n+19)*r*(r-1)//2+r*(26*n*(n-1)+629*n+18)


def parse(text,n,r,policy,legacy=False):
    lines=[s for s in text.splitlines() if s.startswith('ns=')]
    if len(lines)!=1: raise ValueError(text)
    pairs=[s.split('=') for s in lines[0].split()]
    expected={'ns','checksum','allocs','frees'}|({'fields'} if legacy else set())
    if len(pairs)!=len(expected) or {k for k,v in pairs}!=expected: raise ValueError(text)
    row={k:int(v) for k,v in pairs}
    if min(row.values())<0 or row['checksum']!=oracle(n,r,policy): raise ValueError(row)
    if legacy and row['fields']!=r*(4*n+2): raise ValueError(row)
    return row


def load(out):
    m=json.loads((out/'manifest.json').read_text(encoding='utf-8'))
    bad=[p for p,h in m['hashes'].items() if sha(p)!=h]
    if bad: raise RuntimeError(f'Changed evidence: {bad}')
    return m


def build(out):
    if out.exists(): raise SystemExit('Use a fresh evidence directory.')
    out.mkdir(parents=True);src=out/'source';prepare(src)
    for p in [*HERE.glob('*.py'),HERE/'support.c']:
        shutil.copyfile(p,src/p.name)
    variants=json.loads((REPORT/'variants.json').read_text(encoding='utf-8'))
    m={'variants':variants,'hashes':{},'bins':{}}
    def track(*paths):
        for p in paths: m['hashes'][str(p)]=sha(p)
    track(*src.iterdir(),REPORT/'variants.json')
    obj=out/'support.o'
    command(['clang','-O2','-Wall','-Wextra','-Werror','-D_CRT_SECURE_NO_WARNINGS',
             '-c',src/'support.c','-o',obj],out/'support-build.log')
    track(obj)
    for name,variant in variants.items():
        compiler=Path(variant['compiler']);assert sha(compiler)==variant['sha256'];track(compiler)
        for mode in ('gc','no_gc'):
            for kind in ('stock','counted'):
                key=f'{name}-{mode}-{kind}';exe=out/(key+'.exe');ll=out/(key+'.ll')
                env={**os.environ,'TN_INCR_DIR':str(out/(key+'-cache')),
                     'TN_RUNTIME_CACHE_DIR':str(out/(mode+'-'+kind+'-runtime'))}
                cmd=[compiler,'build','--backend','llvm','-O2','--emit-llvm',src/(kind+'.tn'),
                     '--link',obj,'-o',exe]
                if mode=='no_gc':cmd.append('--no-gc')
                text=command(cmd,out/(key+'-build.log'),env);ll.write_text(text,encoding='utf-8')
                if kind=='stock' and ('@tn_alloc_count(' in text or '@tn_free_count(' in text):
                    raise RuntimeError('Counters in stock IR.')
                runtime=list((out/(mode+'-'+kind+'-runtime')).glob('*.o'))
                assert len(runtime)==1,runtime
                m['bins'][key]={'exe':str(exe),'ir':str(ll),'runtime':str(runtime[0]),
                                'helper':str(obj),'name':name,'mode':mode,'kind':kind}
                track(exe,ll,*runtime)
                print('Built',key,flush=True)
    (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8')
    load(out)


def execute(out,info,n,r,policy,tag,timing=False,mutate=False):
    env={**os.environ,'OR_N':str(n),'OR_ROUNDS':str(r),'OR_CASE':str(policy),
         'OR_TIMING':str(int(timing)),'OR_VERIFY':str(int(not timing)),
         'OR_MUTATE':str(int(mutate))}
    log=out/(tag+'.log')
    if log.exists(): raise RuntimeError('Refusing to replace '+str(log))
    text=command([info['exe']],log,env,73 if mutate else 0)
    if mutate:
        assert 'field mismatch' in text;return None
    row=parse(text,n,r,policy)
    if timing:
        assert row['ns']>0 and row['allocs']==row['frees']==0,row
    else: assert row['ns']==0,row
    return row


def verify(out):
    m=load(out);rows=[];negatives=0
    for key,info in m['bins'].items():
        for policy in range(3):
            for n in SIZES:
                row=execute(out,info,n,3,policy,f'verify-{key}-p{policy}-n{n}')
                counted=info['kind']=='counted'
                wanted=(3*(1 if m['variants'][info['name']]['owner_placement'] else 2)
                        if policy==0 else 3 if policy==1 else 1) if counted else 0
                assert row['allocs']==wanted,(key,policy,n,row,wanted)
                assert row['frees']==(wanted if info['mode']=='no_gc' else 0),(key,row)
                rows.append({'key':key,'policy':policy,'n':n,**row})
        if info['kind']=='stock':
            execute(out,info,17,2,0,f'negative-{key}',mutate=True);negatives+=1
            for policy in (3,4,5):
                row=execute(out,info,0,3,policy,f'verify-control-{key}-p{policy}')
                rows.append({'key':key,'policy':policy,'n':0,**row})
    load(out)
    (out/'verification.json').write_text(json.dumps({'manifest_sha256':sha(out/'manifest.json'),
        'records':rows,'negative_controls':negatives},indent=2),encoding='utf-8')
    print('Verified',len(rows),'positive cases and',negatives,'negative controls.')


def balanced(block):
    # Williams square: each version occupies every position and each ordered
    # predecessor pair once per four blocks. Two cycles give eight samples/arm.
    return [NAMES[(i+block)%4] for i in (0,1,3,2)]


def measure(out):
    m=load(out);proof=json.loads((out/'verification.json').read_text(encoding='utf-8'))
    assert proof['manifest_sha256']==sha(out/'manifest.json')
    samples=out/'samples.jsonl'
    if samples.exists(): raise SystemExit('Never overwrite stock samples.')
    calibration=[];summary=[]
    with samples.open('x',encoding='utf-8') as stream:
        for mode in ('gc','no_gc'):
            groups=[(p,n) for p in range(3) for n in SIZES]+[(p,0) for p in (3,4,5)]
            for policy,n in groups:
                r=256
                for attempt in range(3):
                    pilots=[]
                    for name in NAMES:
                        info=m['bins'][f'{name}-{mode}-stock']
                        row=execute(out,info,n,r,policy,f'cal-{mode}-p{policy}-n{n}-a{attempt}-{name}',True)
                        pilots.append(row['ns']);calibration.append({'mode':mode,'policy':policy,'n':n,
                            'rounds':r,'name':name,**row})
                    if min(pilots)>=5000000:break
                    new=min(2000000,max(r+1,math.ceil(r*10000000/min(pilots))))
                    if new==r:break
                    r=new
                group=[]
                for block in range(8):
                    for position,name in enumerate(balanced(block)):
                        info=m['bins'][f'{name}-{mode}-stock']
                        row=execute(out,info,n,r,policy,f'stock-{mode}-p{policy}-n{n}-b{block}-s{position}',True)
                        sample={'mode':mode,'policy':policy,'n':n,'rounds':r,'block':block,
                                'position':position,'name':name,**row}
                        stream.write(json.dumps(sample)+'\n');stream.flush();group.append(sample)
                medians={name:statistics.median(x['ns'] for x in group if x['name']==name) for name in NAMES}
                summary.append({'mode':mode,'policy':policy,'n':n,'rounds':r,'medians_ns':medians,
                    'placement_with_drop':medians['drop']/medians['both'],
                    'placement_without_drop':medians['none']/medians['owner'],
                    'drop_without_placement':medians['none']/medians['drop']})
                print(mode,policy,n,r,medians,flush=True)
    load(out)
    (out/'calibration.json').write_text(json.dumps(calibration,indent=2),encoding='utf-8')
    (out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')


def replay(out):
    previous=HERE.parent/'owner_returns/target'
    manifests={}
    for label in ('baseline_v2','candidate_v2'):manifests[label]=load(previous/label)
    rows=[]
    for mode in ('gc','no_gc'):
        for policy in range(3):
            for n in (0,512):
                for block in range(8):
                    # Reversed ABBA blocks balance any linear time/order effect.
                    order='ABBA' if block%2==0 else 'BAAB'
                    for slot,arm in enumerate(order):
                        label='baseline_v2' if arm=='A' else 'candidate_v2'
                        exe=manifests[label]['bins'][mode+'_stock']['path']
                        env={**os.environ,'OR_N':str(n),'OR_ROUNDS':'128','OR_CASE':str(policy),
                             'OR_TIMING':'1','OR_MUTATE':'0'}
                        text=command([exe],out/f'replay-{mode}-p{policy}-n{n}-b{block}-s{slot}.log',env)
                        row=parse(text,n,128,policy,True)
                        rows.append({'mode':mode,'policy':policy,'n':n,'block':block,'slot':slot,'arm':arm,**row})
    for label in manifests:load(previous/label)
    (out/'replay.json').write_text(json.dumps(rows,indent=2),encoding='utf-8')
    print('Replayed',len(rows),'original-binary samples.')


def self_test():
    assert oracle(17,3,0)==56874 and oracle(0,3,0)==111
    assert oracle(0,3,4)==3 and oracle(0,3,3)==3
    for name in NAMES:
        assert sorted(balanced(b).index(name) for b in range(4))==list(range(4))
    edges=[pair for b in range(4) for pair in zip(balanced(b),balanced(b)[1:])]
    assert len(set(edges))==12
    try:parse('ns=1 checksum=0 allocs=0 frees=0',17,3,0)
    except ValueError:pass
    else:raise AssertionError('Wrong checksum accepted.')
    print('Oracle/parser and four-way balance self-checks passed.')


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('stage',choices=('self-test','build','verify','measure','replay'))
    p.add_argument('--out',type=Path,default=HERE/'target/batch2')
    p.add_argument('--timings-cleared',action='store_true')
    args=p.parse_args();out=args.out.resolve()
    if args.stage in ('measure','replay') and not args.timings_cleared:
        p.error('Wait for an explicitly quiet timing window.')
    if args.stage=='self-test':self_test()
    else:{'build':build,'verify':verify,'measure':measure,'replay':replay}[args.stage](out)
