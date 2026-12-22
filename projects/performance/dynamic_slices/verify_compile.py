"""Validate compiler-emission cohorts against their raw files and balanced orders."""
from pathlib import Path
import hashlib,json,statistics
HERE=Path(__file__).resolve().parent
for cohort in ('compile_default','compile_final','compile_enabled'):
 out=HERE/'target'/cohort;data=json.loads((out/'results.json').read_text(encoding='utf-8'))
 for path,h in data['hashes'].items():assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==h,path
 assert len(data['samples'])==64 and len(data['summary'])==2
 for sample in data['samples']:
  stem=f"{sample['case']}-b{sample['block']}-p{sample['position']}-{sample['arm']}"
  assert hashlib.sha256((out/(stem+'.out')).read_bytes()).hexdigest()==sample['stdout_sha256']
  assert sample['ns']>0
  assert sample['arm']==(('old','new','new','old') if sample['block']%2==0 else ('new','old','old','new'))[sample['position']]
 for row in data['summary']:
  samples=[s for s in data['samples'] if s['case']==row['case']];assert len(samples)==32
  for arm in ('old','new'):assert statistics.median(s['ns'] for s in samples if s['arm']==arm)==row[arm+'_ns']
  ratios=[]
  for block in range(8):
   b=[s for s in samples if s['block']==block]
   ratios.append(statistics.median(s['ns'] for s in b if s['arm']=='old')/statistics.median(s['ns'] for s in b if s['arm']=='new'))
  assert row['ratio']==row['old_ns']/row['new_ns']
  assert (row['block_min'],row['block_max'],row['favorable'])==(min(ratios),max(ratios),sum(r>1 for r in ratios))
 print(cohort,'verified 64 observations, 2 summaries, inputs, output hashes and ABBA/BAAB orders')
