"""Eight-block balanced confirmation; verifies immutable binaries, fields and source hashes."""
from spike import command,sha,ROOT
import json,os,re,statistics
P=ROOT/'projects/performance/dynamic_profitability/target'
OUT=P/'final_safe_fast';OUT.mkdir(exist_ok=False)
base=json.loads((P/'spike/manifest.json').read_text(encoding='utf-8'));hint=json.loads((P/'spike_safe_fast/manifest.json').read_text(encoding='utf-8'))
for m in (base,hint):
 for p,h in m['hashes'].items():assert sha(p)==h,p
samples=[];summary=[]
for kind in ('f32','f64'):
 for mem in ('gc','no_gc'):
  for n,rounds,overlap in ((0,2000000,0),(1,1000000,0),(17,250000,0),(33,150000,0),(65,100000,0),(4097,1024,0),(262145,32,0),(17,100000,1),(65,100000,1)):
   env={**os.environ,'DB_N':str(n),'DB_ROUNDS':str(rounds),'DB_OVERLAP':str(overlap),'DB_TIMING':'1','DB_MUTATE':'0'}
   for variant in ('stock','fast32'):
    values={'off':[],'on':[]}
    for block in range(8):
     for pos,arm in enumerate(('off','on','on','off') if block%2==0 else ('on','off','off','on')):
      source=base if arm=='off' or variant=='stock' else hint;key=f'{kind}-{mem}-'+('off' if arm=='off' else variant);b=source['bins'][key];assert sha(b['exe'])==b['sha256']
      tag=f'{kind}-{mem}-{n}-{overlap}-{variant}-b{block}-p{pos}'
      text=command([b['exe']],OUT/(tag+'.log'),env);r=re.fullmatch(r'ns=(\d+) fields=(\d+)\s*',text);assert r,text
      ns,fields=map(int,r.groups());assert ns>0 and fields==2*(n+2)
      values[arm].append(ns);samples.append(dict(kind=kind,memory=mem,n=n,rounds=rounds,overlap=overlap,variant=variant,block=block,position=pos,arm=arm,ns=ns,exe=b['exe'],sha256=b['sha256']))
    row=dict(kind=kind,memory=mem,n=n,overlap=overlap,variant=variant,ratio=statistics.median(values['off'])/statistics.median(values['on']))
    summary.append(row);print(kind,mem,n,overlap,variant,round(row['ratio'],3),flush=True)
    (OUT/'samples.json').write_text(json.dumps(samples,indent=2),encoding='utf-8');(OUT/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
for m in (base,hint):
 for p,h in m['hashes'].items():assert sha(p)==h,p
print('PASS',len(samples),'timed field-checked runs',flush=True)
