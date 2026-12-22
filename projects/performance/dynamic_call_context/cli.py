"""Balanced frontend+MIR+LLVM emission cost; no native timing mixed in."""
from pathlib import Path
import argparse,hashlib,json,os,statistics,subprocess,time,importlib.util
ROOT=Path(__file__).resolve().parents[3];spec=importlib.util.spec_from_file_location('ctx',Path(__file__).with_name('run.py'));ctx=importlib.util.module_from_spec(spec);spec.loader.exec_module(ctx)

def prepare(out):
 out.mkdir(parents=True,exist_ok=False);m={'hashes':{str(p):ctx.sha(p) for p in (Path(__file__),ctx.OLD,ctx.NEW)},'cases':{}}
 ecs=ROOT/'projects/performance/ecs_churn/target/owner-i4-1/gc-stock/bench.tn'
 for flag in ('0','1'):
  key='ecs'+flag;m['cases'][key]={'source':str(ecs),'flag':flag};m['hashes'][str(ecs)]=ctx.sha(ecs);m['hashes'][str(ecs.parent/'ecs.tn')]=ctx.sha(ecs.parent/'ecs.tn')
 for count in (64,256):
  src=out/f'caller_{count}.tn';body=''.join(f'let k{i}:usize=n;' for i in range(128))+'\n'+''.join(f'if(k{i%128}<=1){{kernel(write d,s,k{i%128});}}\n' for i in range(count))
  src.write_text('function kernel(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void{let i:usize=0;while(i<n){d[i]=s[i]*2.0+1.0;i=i+1;}}\nfunction caller(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void{'+body+'}\nfunction main():void{}\n',encoding='utf-8');key=f'caller{count}';m['cases'][key]={'source':str(src),'flag':'1'};m['hashes'][str(src)]=ctx.sha(src)
 (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8');print('prepared CLI cases',list(m['cases']))

def measure(out):
 m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(ctx.sha(p)==h for p,h in m['hashes'].items());rows=[];summary=[]
 for key,c in m['cases'].items():
  for block in range(8):
   for pos,arm in enumerate(('old','new','new','old') if block%2==0 else ('new','old','old','new')):
    env={**os.environ,'TN_EXPERIMENTAL_DYNAMIC_LOOPS':c['flag'],'TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_INCR_DIR':str(out/('cache-'+arm))};t=time.perf_counter_ns();p=subprocess.run([str(ctx.OLD if arm=='old' else ctx.NEW),'check','-O2','--emit-llvm','--emit-mir',c['source']],env=env,capture_output=True,timeout=180);ns=time.perf_counter_ns()-t;assert p.returncode==0,(key,p.stderr[-1000:]);assert b'; ModuleID' in p.stdout
    tag=f'{key}-b{block}-p{pos}';stdout=out/(tag+'.out');stderr=out/(tag+'.err');stdout.write_bytes(p.stdout);stderr.write_bytes(p.stderr);rows.append(dict(case=key,arm=arm,block=block,position=pos,ns=ns,stdout=str(stdout),stdout_sha256=ctx.sha(stdout),stderr=str(stderr),stderr_sha256=ctx.sha(stderr),code=p.returncode))
  rr=[r for r in rows if r['case']==key];med={a:statistics.median(r['ns'] for r in rr if r['arm']==a) for a in ('old','new')};ratio=med['old']/med['new'];summary.append(dict(case=key,ratio=ratio,old_ns=med['old'],new_ns=med['new']));print(key,round(ratio,3),flush=True);(out/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');(out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
 assert all(ctx.sha(p)==h for p,h in m['hashes'].items());print('PASS',len(rows),'CLI observations',flush=True)
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path);a=p.parse_args();globals()[a.action](a.out.resolve())
