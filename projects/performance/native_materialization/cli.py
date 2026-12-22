"""Separate debug-compiler emission cohort with general and unchanged controls."""
from pathlib import Path
import argparse, importlib.util, json, os, statistics, subprocess, time
HERE=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('bench',HERE/'run.py');bench=importlib.util.module_from_spec(spec);spec.loader.exec_module(bench)
def prepare(out):
    out.mkdir(parents=True,exist_ok=False)
    m={'hashes':{str(p):bench.sha(p) for p in (Path(__file__),HERE/'run.py',*bench.PINS.values())},'cases':{}}
    chain=''.join(f'function h{i}(read x:vec<f32,4>):vec<f32,4>{{let value='+ (f'h{i+1}(x)' if i<63 else 'x*0.5+0.125')+';return value;}' for i in range(64))+'function main():void{}'
    cases=[('integer','function sum(read n:usize):usize{let i:usize=0;let s:usize=0;while(i<n){s=s+i;i=i+1;}return s;}function main():void{println(sum(100));}','0','baseline',True),
           ('native_named',bench.source('native_named','f32',False),'0','baseline',False),
           ('native_direct',bench.source('native_direct','f64',False),'0','baseline',False),
           ('splat64','function splat(read x:f32,read v:vec<f32,64>):vec<f32,64>{return v*x;}function main():void{}','0','baseline',False),
           ('chain64',chain,'0','baseline',False),
           ('owner_off',bench.source('owner4k','u64',False),'0','stage5',True),
           ('owner_on',bench.source('owner4k','u64',False),'1','stage5',False)]
    for key,text,mode,old,identical in cases:
        src=out/(key+'.tn');src.write_text(text,encoding='utf-8');m['hashes'][str(src)]=bench.sha(src)
        m['cases'][key]=dict(source=str(src),mode=mode,old=old,identical=identical)
    (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8');print('prepared',len(cases),'CLI cases',flush=True)
def invoke(out,key,c,arm,tag):
    env={**os.environ,'TN_EXPERIMENTAL_OWNER_SLOTS':c['mode'],'TN_EXPERIMENTAL_DYNAMIC_LOOPS':'0','TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_INCR_DIR':str(out/('cache-'+arm))}
    start=time.perf_counter_ns();p=subprocess.run([str(bench.PINS['candidate' if arm=='new' else c['old']]),'check','-O2','--emit-mir','--emit-llvm',c['source']],env=env,capture_output=True,timeout=180);ns=time.perf_counter_ns()-start
    stdout,stderr=out/(tag+'.out'),out/(tag+'.err');stdout.write_bytes(p.stdout);stderr.write_bytes(p.stderr)
    assert p.returncode==0,(key,arm,p.stderr[-1300:]);assert b'; ModuleID' in p.stdout
    return dict(case=key,arm=arm,ns=ns,code=p.returncode,stdout=str(stdout),stdout_sha256=bench.sha(stdout),stderr=str(stderr),stderr_sha256=bench.sha(stderr))
def measure(out):
    m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(bench.sha(p)==h for p,h in m['hashes'].items());assert not (out/'samples.json').exists();rows=[];summaries=[];warm=[]
    for key,c in m['cases'].items():
        for arm in ('old','new'):warm.append(invoke(out,key,c,arm,key+'-warm-'+arm))
        for block in range(8):
            for pos,arm in enumerate(('old','new','new','old') if block%2==0 else ('new','old','old','new')):
                r=invoke(out,key,c,arm,f'{key}-b{block}-p{pos}');r.update(block=block,position=pos);rows.append(r)
        rr=[r for r in rows if r['case']==key];med={a:statistics.median(r['ns'] for r in rr if r['arm']==a) for a in ('old','new')}
        if c['identical']:
            def module(r):
                text=Path(r['stdout']).read_bytes().replace(b'\r\n',b'\n');return text[text.index(b'; ModuleID'):]
            assert len({module(r) for r in rr})==1,key
        summaries.append(dict(case=key,old_ns=med['old'],new_ns=med['new'],ratio=med['old']/med['new']));print(summaries[-1],flush=True)
        for name,value in [('samples',rows),('summary',summaries),('warmups',warm)]: (out/(name+'.json')).write_text(json.dumps(value,indent=2),encoding='utf-8')
    assert all(bench.sha(p)==h for p,h in m['hashes'].items());print('PASS',len(rows),'CLI samples',len(warm),'warmups',flush=True)
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path);a=p.parse_args();globals()[a.action](a.out.resolve())
