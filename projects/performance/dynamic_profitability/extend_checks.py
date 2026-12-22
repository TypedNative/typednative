"""Exercise threshold boundaries and overlaps above every outlined cutoff."""
from spike import command,sha,ROOT
import json,os
P=ROOT/'projects/performance/dynamic_profitability/target';OUT=P/'extended_checks';OUT.mkdir(exist_ok=False);rows=[]
for tag in ('spike','spike_packed2','spike_inline','spike_fast','spike_private','spike_hint','spike_safe_fast'):
 m=json.loads((P/tag/'manifest.json').read_text(encoding='utf-8'))
 for key,b in m['bins'].items():
  assert sha(b['exe'])==b['sha256']
  for n,overlap in ((31,0),(32,0),(64,0),(128,0),(256,0),(257,0),(257,1),(4097,1)):
   env={**os.environ,'DB_N':str(n),'DB_ROUNDS':'7','DB_OVERLAP':str(overlap),'DB_TIMING':'0','DB_MUTATE':'0'}
   log=OUT/f'{tag}-{key}-{n}-{overlap}.log';result=command([b['exe']],log,env);assert result==f'ns=0 fields={2*(n+2)}\n'
   rows.append(dict(cohort=tag,key=key,n=n,overlap=overlap,rounds=7,exe=b['exe'],sha256=b['sha256'],log=str(log)))
 (OUT/'checks.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');print(tag,len(rows),'positive cases',flush=True)
print('PASS',len(rows),'boundary and above-cutoff overlap executions')
