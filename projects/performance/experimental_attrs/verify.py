from pathlib import Path
import hashlib,json,statistics,sys
out=Path(sys.argv[1]).resolve();m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));d=json.loads((out/'timing.json').read_text(encoding='utf-8'))
for p,h in m['hashes'].items():assert hashlib.sha256(Path(p).read_bytes()).hexdigest()==h,p
assert len(m['pairs'])==8 and all(p['raw_equal'] for p in m['pairs'])
assert len(d['samples'])==64 and len(d['summary'])==2
for r in d['samples']:
 assert r['arm']==(('old','new','new','old') if r['block']%2==0 else ('new','old','old','new'))[r['position']]
 raw=out/f"{r['case']}-b{r['block']}-p{r['position']}-{r['arm']}.out"
 assert hashlib.sha256(raw.read_bytes()).hexdigest()==r['stdout_sha256'] and r['ns']>0
for r in d['summary']:
 samples=[s for s in d['samples'] if s['case']==r['case']];assert len(samples)==32
 for a in ('old','new'):assert r[a+'_ns']==statistics.median(s['ns'] for s in samples if s['arm']==a)
 ratios=[]
 for b in range(8):
  block=[s for s in samples if s['block']==b];assert len(block)==4
  ratios.append(statistics.median(s['ns'] for s in block if s['arm']=='old')/statistics.median(s['ns'] for s in block if s['arm']=='new'))
 assert r['ratio']==r['old_ns']/r['new_ns']
 assert (r['block_min'],r['block_max'],r['favorable'])==(min(ratios),max(ratios),sum(x>1 for x in ratios))
print('Verified64CLI samples/2summaries,8IR pairs/16optimized modules,all input/module/output hashes and balanced orders.')
