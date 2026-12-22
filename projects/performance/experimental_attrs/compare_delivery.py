"""Compiler attribute-selection compatibility and balanced CLI emission cost."""
from pathlib import Path
import argparse,hashlib,json,os,re,statistics,subprocess,time
HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
PINS={'old':ROOT/'reports/dynamic-loops/tn-delivery-final.exe','new':ROOT/'reports/experimental-attrs/tn-delivery.exe'}
CASES={'small':ROOT/'projects/performance/bounds_effects/target/final2/scalar_calls.tn','ecs':ROOT/'projects/performance/ecs_churn/target/owner-i4-1/gc-stock/bench.tn'}
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def base_env():return {**os.environ,'TN_EXPERIMENTAL_DYNAMIC_LOOPS':'0','TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_EXPERIMENTAL_BOUNDS_CHECKS':'0'}
def prepare(out):
 out.mkdir(parents=True,exist_ok=False)
 paths=[Path(__file__),*PINS.values(),*CASES.values(),CASES['ecs'].parent/'ecs.tn']
 paths += [ROOT/f'projects/performance/dynamic_slices/target/delivery/{kind}.tn' for kind in ('f32','f64')]
 hashes={str(p):sha(p) for p in paths};pairs=[]
 for kind in ('f32','f64'):
  source=ROOT/f'projects/performance/dynamic_slices/target/delivery/{kind}.tn'
  for mem in ('gc','no_gc'):
   for flag in ('0','1'):
    modules=[]
    for arm,compiler in PINS.items():
     key=f'{kind}-{mem}-{flag}-{arm}'
     cmd=[str(compiler),'check','-O2','--emit-llvm','--emit-mir',str(source)]+(['--no-gc'] if mem=='no_gc' else [])
     env={**base_env(),'TN_EXPERIMENTAL_DYNAMIC_LOOPS':flag,'TN_INCR_DIR':str(out/('cache-'+key))}
     p=subprocess.run(cmd,capture_output=True,env=env,timeout=300);assert p.returncode==0,(key,p.stderr[-1000:])
     (out/(key+'.out')).write_bytes(p.stdout);(out/(key+'.err')).write_bytes(p.stderr)
     raw=p.stdout[p.stdout.index(b'; ModuleID'):].replace(b'\r\n',b'\n').rstrip(b'\n')+b'\n';ll=out/(key+'.ll');ll.write_bytes(raw);modules.append(raw)
     opt=out/(key+'-optimized.ll');p=subprocess.run(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-S','-emit-llvm',str(ll),'-o',str(opt)],capture_output=True);assert p.returncode==0,(key,p.stderr[-1000:])
     ir=opt.read_text(encoding='utf-8');assert ('fmul <' in ir)==(flag=='1') and ('fadd <' in ir)==(flag=='1'),key
     hashes[str(ll)]=sha(ll);hashes[str(opt)]=sha(opt)
    pairs.append({'kind':kind,'memory':mem,'global_mode':flag,'raw_equal':modules[0]==modules[1]})
 (out/'manifest.json').write_text(json.dumps({'hashes':hashes,'pairs':pairs},indent=2),encoding='utf-8');print('16 modules optimized/verified; identical pairs:',sum(p['raw_equal'] for p in pairs),'/8',flush=True)
def measure(out):
 assert (ROOT/'reports/experimental-attrs/nextest.exit').read_text(encoding='utf-8').strip()=='0'
 m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(sha(p)==h for p,h in m['hashes'].items())
 samples=[];summary=[]
 for label,source in CASES.items():
  env={**base_env(),'TN_INCR_DIR':str(out/'timing-cache')}
  for block in range(8):
   for position,arm in enumerate(('old','new','new','old') if block%2==0 else ('new','old','old','new')):
    start=time.perf_counter_ns();p=subprocess.run([str(PINS[arm]),'check','--emit-llvm','--emit-mir',str(source)],capture_output=True,env=env,timeout=120);elapsed=time.perf_counter_ns()-start
    stem=f'{label}-b{block}-p{position}-{arm}';(out/(stem+'.out')).write_bytes(p.stdout);(out/(stem+'.err')).write_bytes(p.stderr);assert p.returncode==0,(stem,p.stderr[-1000:]);assert b'; ModuleID' in p.stdout
    samples.append({'case':label,'block':block,'position':position,'arm':arm,'ns':elapsed,'stdout_sha256':hashlib.sha256(p.stdout).hexdigest()})
  selected=[s for s in samples if s['case']==label];med={a:statistics.median(s['ns'] for s in selected if s['arm']==a) for a in PINS};ratios=[]
  for b in range(8):
   rows=[s for s in selected if s['block']==b];ratios.append(statistics.median(s['ns'] for s in rows if s['arm']=='old')/statistics.median(s['ns'] for s in rows if s['arm']=='new'))
  summary.append({'case':label,'old_ns':med['old'],'new_ns':med['new'],'ratio':med['old']/med['new'],'favorable':sum(r>1 for r in ratios),'block_min':min(ratios),'block_max':max(ratios)})
 assert all(sha(p)==h for p,h in m['hashes'].items())
 (out/'timing.json').write_text(json.dumps({'samples':samples,'summary':summary},indent=2),encoding='utf-8');print(json.dumps(summary,indent=2),flush=True)
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path);args=p.parse_args();globals()[args.action](args.out.resolve())
