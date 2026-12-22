"""Reconcile raw observations, immutable inputs and every summary row independently."""
import hashlib,json,re,statistics
from pathlib import Path
import sys
out=Path(sys.argv[1]).resolve()
manifest=json.loads((out/'manifest.json').read_text(encoding='utf-8'))
sha=lambda p:hashlib.sha256(Path(p).read_bytes()).hexdigest()
for path,digest in manifest['hashes'].items():assert sha(path)==digest,path
for key,entry in manifest['bins'].items():
 assert sha(entry['exe'])==entry['sha256'],key
 assert sha(out/(key+'.ll'))==entry['raw_ir'],key
 assert sha(out/(key+'-optimized.ll'))==entry['optimized_ir'],key
 for op in ('fmul <','fadd <'):assert ((op in (out/(key+'-optimized.ll')).read_text(encoding='utf-8'))==(key.endswith('-1'))),key

def raw(tag):
 assert (out/(tag+'.log.exit')).read_text(encoding='utf-8').strip()=='0',tag
 text=(out/(tag+'.log')).read_text(encoding='utf-8')
 m=re.fullmatch(r'ns=(\d+) fields=(\d+)\s*',text);assert m,tag
 return tuple(map(int,m.groups()))
for check in manifest['checks']:
 assert raw(f"{check['key']}-check-{check['n']}-{check['overlap']}")==(0,2*(check['n']+2))
for key in manifest['bins']:
 assert (out/(key+'-mutation.log.exit')).read_text(encoding='utf-8').strip()=='75'
 assert 'field mismatch' in (out/(key+'-mutation.log')).read_text(encoding='utf-8')
samples=json.loads((out/'samples.json').read_text(encoding='utf-8'))
summary=json.loads((out/'summary.json').read_text(encoding='utf-8'))
assert len(manifest['checks'])==112 and manifest['negative']==8 and len(samples)==768 and len(summary)==24
for s in samples:
 assert raw(f"{s['key']}-b{s['block']}-p{s['position']}")==(s['ns'],s['fields'])
 assert s['fields']==2*(s['n']+2) and s['ns']>0
 assert s['mode']==(('0','1','1','0') if s['block']%2==0 else ('1','0','0','1'))[s['position']]
for row in summary:
 selected=[s for s in samples if s['key']==row['key']];assert len(selected)==32
 for mode in ('0','1'):
  assert raw(row['key']+'-warm-'+mode)[0]>0
  assert row['off_ns' if mode=='0' else 'on_ns']==statistics.median(s['ns'] for s in selected if s['mode']==mode)
 assert row['ratio']==row['off_ns']/row['on_ns']
 ratios=[]
 for block in range(8):
  b=[s for s in selected if s['block']==block];assert len(b)==4
  ratios.append(statistics.median(s['ns'] for s in b if s['mode']=='0')/statistics.median(s['ns'] for s in b if s['mode']=='1'))
 assert (row['block_min'],row['block_max'],row['favorable_blocks'])==(min(ratios),max(ratios),sum(r>1 for r in ratios))
print('verified',len(manifest['hashes']),'input hashes,',len(manifest['bins']),'native/raw/optimized hashes,',len(samples),'stock samples, 48 warmups, 112 positives, 8 mutation rejections,',len(summary),'summary rows')
print('stock field comparisons:',sum(s['fields'] for s in samples))
