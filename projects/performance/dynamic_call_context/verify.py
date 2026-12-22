"""Independent input/log/order/median/PE code verifier for the context campaign."""
from pathlib import Path
import argparse,hashlib,json,re,statistics,struct
from collections import defaultdict
ROOT=Path(__file__).resolve().parents[3]
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def pe_text(p):
 b=Path(p).read_bytes();at=struct.unpack_from('<I',b,0x3c)[0];assert b[at:at+4]==b'PE\0\0';n=struct.unpack_from('<H',b,at+6)[0];opt=struct.unpack_from('<H',b,at+20)[0]
 for i in range(n):
  q=at+24+opt+i*40
  if b[q:q+8].rstrip(b'\0')==b'.text':
   size=struct.unpack_from('<I',b,q+8)[0];offset=struct.unpack_from('<I',b,q+20)[0];return hashlib.sha256(b[offset:offset+size]).hexdigest()
 raise AssertionError(p)

def alpha_equal(old,new):
 pattern=r'%tn_s[0-9]+_[0-9]+'
 def parts(ir):
  defs={};rest=[]
  for line in ir.splitlines():
   m=re.match(r'^(%tn_s[0-9]+_[0-9]+) = type (.*)$',line)
   if m:defs[m[1]]=m[2]
   else:rest.append(line)
  return defs,'\n'.join(rest)
 od,ob=parts(old);nd,nb=parts(new)
 assert re.split(pattern,ob)==re.split(pattern,nb)
 mapping={}
 for a,b in zip(re.findall(pattern,ob),re.findall(pattern,nb)):
  assert mapping.get(a,b)==b;mapping[a]=b
 for a in od:mapping.setdefault(a,a)
 assert len(set(mapping.values()))==len(mapping) and set(mapping.values())==set(nd)
 for a,rhs in od.items():assert re.sub(pattern,lambda m:mapping[m[0]],rhs)==nd[mapping[a]]
 return True

def verify_cli(out):
 m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(sha(p)==h for p,h in m['hashes'].items());rows=json.loads((out/'samples.json').read_text(encoding='utf-8'));reported=json.loads((out/'summary.json').read_text(encoding='utf-8'));summary=[]
 for r in rows:
  assert r['code']==0 and r['ns']>0 and sha(r['stdout'])==r['stdout_sha256'] and sha(r['stderr'])==r['stderr_sha256']
  assert r['arm']==(('old','new','new','old') if r['block']%2==0 else ('new','old','old','new'))[r['position']]
 for key in m['cases']:
  items=[r for r in rows if r['case']==key];assert len(items)==32 and len({(r['block'],r['position']) for r in items})==32
  med={a:statistics.median(r['ns'] for r in items if r['arm']==a) for a in ('old','new')};ratio=med['old']/med['new'];ratios=[statistics.median(r['ns'] for r in items if r['arm']=='old' and r['block']==b)/statistics.median(r['ns'] for r in items if r['arm']=='new' and r['block']==b) for b in range(8)]
  reference=next(r for r in reported if r['case']==key);assert abs(reference['ratio']-ratio)<1e-12;summary.append({**reference,'favorable':sum(x>1 for x in ratios),'block_min':min(ratios),'block_max':max(ratios)})
 result={'samples':len(rows),'summary':summary};(out/'verified.json').write_text(json.dumps(result,indent=2),encoding='utf-8');print('PASS CLI',len(rows),'samples',len(summary),'summaries')

def verify(out,ecs=False):
 m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(sha(p)==h for p,h in m['hashes'].items());code={}
 for key,b in m['bins'].items():
  assert sha(b['exe'])==b['sha256'];assert sha(out/(key+'.ll'))==b['raw_ir'];code[key]=pe_text(b['exe'])
  if 'optimized_ir' in b:assert sha(out/(key+'-optimized.ll'))==b['optimized_ir']
  assert Path(str(out/(key+'-mutation.log'))+'.exit').read_text(encoding='utf-8').strip()==str(73 if ecs else 75)
  for f in out.glob(key+'-check-*.log'):
   assert Path(str(f)+'.exit').read_text(encoding='utf-8').strip()=='0'
 for check in m['checks']:
  if ecs:
   f=out/f"{check['key']}-check-{check['n']}-{check['policy']}.log";pairs=dict(x.split('=') for x in f.read_text(encoding='utf-8').strip().split());assert int(pairs['fields'])==check['fields'];assert not any(int(pairs[k]) for k in ('build_ns','plan_ns','move_ns','drop_ns'))
  else:
   f=out/f"{check['key']}-check-{check['n']}-{check['overlap']}.log";assert f.read_text(encoding='utf-8').strip()==f"ns=0 fields={2*(check['n']+2)}"
 pairs=[]
 for key in m['bins']:
  if key.endswith('-old'):
   other=key[:-3]+'new';raw=(out/(key+'.ll')).read_bytes()==(out/(other+'.ll')).read_bytes();pairs.append(dict(pair=key[:-4],raw_equal=raw,text_equal=code[key]==code[other]))
   if ecs:alpha_equal((out/(key+'.ll')).read_text(encoding='utf-8'),(out/(other+'.ll')).read_text(encoding='utf-8'))
 result={'builds':len(m['bins']),'positive':len(m['checks']),'negative':m['negative'],'pairs':pairs,'cohorts':{}}
 for timing in sorted(out.glob('timing*')):
  if not timing.is_dir() or not (timing/'samples.json').exists():continue
  rows=json.loads((timing/'samples.json').read_text(encoding='utf-8'));reported=json.loads((timing/'summary.json').read_text(encoding='utf-8'));groups=defaultdict(list)
  for r in rows:
   assert sha(m['bins'][r['key']]['exe'])==m['bins'][r['key']]['sha256'];assert r['ns']>0
   assert r['arm']==(('old','new','new','old') if r['block']%2==0 else ('new','old','old','new'))[r['position']]
   log=Path(r['log']);assert Path(str(log)+'.exit').read_text(encoding='utf-8').strip()=='0'
   if ecs:
    fields=dict(x.split('=') for x in log.read_text(encoding='utf-8').strip().split());assert int(fields['fields'])==r['fields'];assert sum(int(fields[k]) for k in ('build_ns','plan_ns','move_ns','drop_ns'))==r['ns'];key=(r['memory'],r['flag'],r['policy'])
   else:
    assert log.read_text(encoding='utf-8').strip()==f"ns={r['ns']} fields={2*(r['n']+2)}";key=(r['kind'],r['family'],r['memory'],r['n'],r['overlap'])
   groups[key].append(r)
  summary=[]
  for key,items in groups.items():
   blocks=max(r['block'] for r in items)+1;assert len(items)==blocks*4;assert len({(r['block'],r['position']) for r in items})==blocks*4
   med={a:statistics.median(r['ns'] for r in items if r['arm']==a) for a in ('old','new')};ratio=med['old']/med['new'];ratios=[statistics.median(r['ns'] for r in items if r['arm']=='old' and r['block']==b)/statistics.median(r['ns'] for r in items if r['arm']=='new' and r['block']==b) for b in range(blocks)]
   reference=next(r for r in reported if ((r['memory'],r['flag'],r['policy']) if ecs else (r['kind'],r['family'],r['memory'],r['n'],r['overlap']))==key);assert abs(reference['ratio']-ratio)<1e-12
   summary.append({**reference,'blocks':blocks,'favorable':sum(r>1 for r in ratios),'block_min':min(ratios),'block_max':max(ratios),'old_ns':med['old'],'new_ns':med['new']})
  assert len(summary)==len(reported);result['cohorts'][timing.name]={'samples':len(rows),'summary':summary}
 (out/'verified.json').write_text(json.dumps(result,indent=2),encoding='utf-8');print('PASS',out.name,result['builds'],'builds',result['positive'],'positive',result['negative'],'negative',[(k,v['samples']) for k,v in result['cohorts'].items()]);return result
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('out',type=Path);p.add_argument('--ecs',action='store_true');p.add_argument('--cli',action='store_true');a=p.parse_args();verify_cli(a.out.resolve()) if a.cli else verify(a.out.resolve(),a.ecs)
