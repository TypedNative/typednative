"""Separate debug-compiler emission cost. measure requires coordinator release."""
from pathlib import Path
import argparse
import json
import os
import statistics
import subprocess
import time
import run as bench

HERE=Path(__file__).resolve().parent
CASES=('small_f32','chain_f64','bits_u64','repeated','nohelper')


def prepare(out):
    bench.require(all(p.exists() for p in bench.PINS.values()),'Both compiler pins are required')
    out.mkdir(parents=True,exist_ok=False)
    inputs=(HERE/'cli.py',HERE/'run.py',HERE/'support.c',HERE/'README.md',*bench.PINS.values())
    m=dict(hashes={str(p):bench.sha(p) for p in inputs},cases={})
    for case in CASES:
        src=out/(case+'.tn');src.write_text(bench.source(case),encoding='utf-8')
        m['hashes'][str(src)]=bench.sha(src)
        m['cases'][case]=dict(source=str(src),identical=case in ('repeated','nohelper'))
    (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8')
    print('PASS prepared five CLI cases; no compiler invocation or timings',flush=True)


def invoke(out,case,c,arm,tag):
    stdout,stderr=out/(tag+'.out'),out/(tag+'.err')
    bench.require(not stdout.exists() and not stderr.exists(),f'Would overwrite {tag}')
    env={**os.environ,'TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_EXPERIMENTAL_DYNAMIC_LOOPS':'0',
         'TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_INCR_DIR':str(out/('cache-'+arm))}
    command=[str(bench.PINS[arm]),'check','-O2','--emit-mir','--emit-llvm',c['source']]
    start=time.perf_counter_ns();result=subprocess.run(command,env=env,capture_output=True,timeout=180);ns=time.perf_counter_ns()-start
    stdout.write_bytes(result.stdout);stderr.write_bytes(result.stderr)
    bench.require(result.returncode==0 and b'; ModuleID' in result.stdout,f'CLI failure: {tag}: {result.stderr[-1000:]!r}')
    return dict(case=case,arm=arm,ns=ns,code=result.returncode,command=command,
        stdout=str(stdout),stderr=str(stderr),stdout_sha256=bench.sha(stdout),stderr_sha256=bench.sha(stderr))


def measure(out):
    m=json.loads((out/'manifest.json').read_text())
    for p,h in m['hashes'].items():bench.require(bench.sha(p)==h,f'Frozen CLI input changed: {p}')
    bench.require(not (out/'samples.json').exists(),'CLI samples already exist')
    rows,warmups,summaries=[],[],[]
    for case,c in m['cases'].items():
        for arm in ('old','new'):warmups.append(invoke(out,case,c,arm,case+'-warm-'+arm))
        for block in range(8):
            order=('old','new','new','old') if block%2==0 else ('new','old','old','new')
            for position,arm in enumerate(order):
                row=invoke(out,case,c,arm,f'{case}-b{block}-p{position}');row.update(block=block,position=position);rows.append(row)
        rr=[r for r in rows if r['case']==case]
        med={a:statistics.median(r['ns'] for r in rr if r['arm']==a) for a in ('old','new')}
        br=[statistics.median(r['ns'] for r in rr if r['block']==b and r['arm']=='old')/statistics.median(r['ns'] for r in rr if r['block']==b and r['arm']=='new') for b in range(8)]
        if c['identical']:
            modules=[]
            for r in rr:
                data=Path(r['stdout']).read_bytes().replace(b'\r\n',b'\n');modules.append(data[data.index(b'; ModuleID'):])
            bench.require(len(set(modules))==1,f'CLI control differs: {case}')
        summaries.append(dict(case=case,old_ns=med['old'],new_ns=med['new'],ratio=med['old']/med['new'],
            new_cost_percent=(med['new']/med['old']-1)*100,block_ratios=br,favorable_blocks=sum(v>1 for v in br)))
        print(summaries[-1],flush=True)
        for name,value in [('samples',rows),('summary',summaries),('warmups',warmups)]:
            (out/(name+'.json')).write_text(json.dumps(value,indent=2),encoding='utf-8')
    for p,h in m['hashes'].items():bench.require(bench.sha(p)==h,f'Frozen CLI input changed after timing: {p}')
    bench.require(len(rows)==160 and len(warmups)==10,'CLI matrix incomplete');print('PASS 160 CLI samples, 10 warmups',flush=True)


if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path)
    args=p.parse_args();globals()[args.action](args.out.resolve())
