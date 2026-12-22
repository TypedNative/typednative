"""Independent artifact verifier and report tables; no compiler or timing subprocesses."""
from pathlib import Path
from collections import defaultdict,Counter
import hashlib,json,re,statistics,struct
ROOT=Path(__file__).resolve().parents[3];P=ROOT/'projects/performance/dynamic_profitability/target'
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def text_size(exe):
 b=Path(exe).read_bytes();pe=struct.unpack_from('<I',b,0x3c)[0];assert b[pe:pe+4]==b'PE\0\0'
 count=struct.unpack_from('<H',b,pe+6)[0];optional=struct.unpack_from('<H',b,pe+20)[0]
 for i in range(count):
  at=pe+24+optional+40*i
  if b[at:at+8].rstrip(b'\0')==b'.text':return struct.unpack_from('<I',b,at+8)[0]
 raise AssertionError(exe)
all_bins={};prepared={};input_hashes={};evidence=[]
base=ROOT/'projects/performance/dynamic_slices/target/delivery'
compat=ROOT/'projects/performance/experimental_attrs/target/delivery'
for manifest in (base/'manifest.json',compat/'manifest.json'):
 original=json.loads(manifest.read_text(encoding='utf-8'))
 for p,h in original['hashes'].items():assert sha(p)==h,p;input_hashes[p]=h
for kind in ('f32','f64'):
 for mem in ('gc','no_gc'):
  for mode in ('0','1'):
   a=(base/f'{kind}-{mem}-{mode}.ll').read_bytes().replace(b'\r\n',b'\n').rstrip(b'\n')
   b=(compat/f'{kind}-{mem}-{mode}-new.ll').read_bytes().replace(b'\r\n',b'\n').rstrip(b'\n')
   assert a==b,(kind,mem,mode)

for tag in ('spike','spike_packed2','spike_inline','spike_fast','spike_private','spike_hint','spike_safe_fast'):
 directory=P/tag;m=json.loads((directory/'manifest.json').read_text(encoding='utf-8'))
 for p,h in m['hashes'].items():assert sha(p)==h,p;input_hashes[p]=h
 checks=mutations=0
 for key,b in m['bins'].items():
  assert sha(b['exe'])==b['sha256'],key;assert sha(directory/(key+'.ll'))==b['ll'],key
  opt=directory/(key+'-optimized.ll');assert sha(opt)==b['optimized'],key
  logs=list(directory.glob(key+'-check-*.log'));assert len(logs)==8,(tag,key,len(logs))
  for log in logs:
   n=int(log.stem.rsplit('-',2)[1]);assert log.read_text(encoding='utf-8').strip()==f'ns=0 fields={2*(n+2)}'
   assert Path(str(log)+'.exit').read_text(encoding='utf-8').strip()=='0';checks+=1
  assert Path(str(directory/(key+'-mutation.log'))+'.exit').read_text(encoding='utf-8').strip()=='75';mutations+=1
  ir=opt.read_text(encoding='utf-8');functions={}
  for f in re.finditer(r'^define [^\n]*@([\w.]+)\([^\n]*\{',ir,re.M):functions[f.group(1)]=ir[f.end():ir.index('\n}',f.end())]
  todo=['tn_f130'];seen=set();vectors=[]
  while todo:
   name=todo.pop()
   if name in seen or name not in functions:continue
   seen.add(name);body=functions[name]
   if 'fmul <' in body:vectors.append(name)
   todo.extend(re.findall(r'\bcall [^\n]*?@([\w.]+)\(',body))
  evidence.append(dict(cohort=tag,key=key,text_bytes=text_size(b['exe']),reachable_vector_functions=sorted(vectors),main_vector_ops=functions['tn_f130'].count('fmul <'),main_kernel_call='@tn_f129(' in functions['tn_f130']))
  all_bins[b['exe']]=b['sha256']
 prepared[tag]=dict(binaries=len(m['bins']),positive=checks,negative=mutations)
summary={};tables={}
for tag,blocks in (('pilot_hint',2),('pilot_safe_fast',2),('final_safe_fast',8)):
 directory=P/tag;rows=json.loads((directory/'samples.json').read_text(encoding='utf-8'));reported=json.loads((directory/'summary.json').read_text(encoding='utf-8'));groups=defaultdict(list)
 for r in rows:
  assert all_bins[r['exe']]==r['sha256'];assert sha(r['exe'])==r['sha256'];assert r['ns']>0
  order=('off','on','on','off') if r['block']%2==0 else ('on','off','off','on');assert r['arm']==order[r['position']]
  name=f"{r['kind']}-{r['memory']}-{r['n']}-{r['overlap']}-{r['variant']}-b{r['block']}-p{r['position']}.log"
  assert (directory/name).read_text(encoding='utf-8').strip()==f"ns={r['ns']} fields={2*(r['n']+2)}"
  assert Path(str(directory/name)+'.exit').read_text(encoding='utf-8').strip()=='0'
  groups[(r['kind'],r['memory'],r['n'],r['overlap'],r['variant'])].append(r)
 out=[]
 for key,items in groups.items():
  assert len(items)==blocks*4
  assert len({(r['block'],r['position']) for r in items})==blocks*4
  off=[r['ns'] for r in items if r['arm']=='off'];on=[r['ns'] for r in items if r['arm']=='on'];ratio=statistics.median(off)/statistics.median(on)
  blockratios=[statistics.median([r['ns'] for r in items if r['block']==b and r['arm']=='off'])/statistics.median([r['ns'] for r in items if r['block']==b and r['arm']=='on']) for b in range(blocks)]
  kind,mem,n,overlap,variant=key
  reported_row=next(r for r in reported if (r['kind'],r['memory'],r['n'],r['overlap'],r['variant'])==key)
  assert abs(reported_row['ratio']-ratio)<1e-12
  out.append(dict(kind=kind,memory=mem,n=n,overlap=overlap,variant=variant,ratio=ratio,blocks_favorable=sum(x>1 for x in blockratios),block_min=min(blockratios),block_max=max(blockratios),median_off_ns=statistics.median(off),median_on_ns=statistics.median(on)))
 assert len(out)==len(reported);tables[tag]=out;summary[tag]=dict(samples=len(rows),comparisons=len(out),blocks=blocks)
extended=json.loads((P/'extended_checks/checks.json').read_text(encoding='utf-8'))
assert len(extended)==sum(v['binaries'] for v in prepared.values())*8
assert len({(r['cohort'],r['key'],r['n'],r['overlap']) for r in extended})==len(extended)
for r in extended:
 assert all_bins[r['exe']]==r['sha256'] and sha(r['exe'])==r['sha256']
 assert Path(r['log']).read_text(encoding='utf-8').strip()==f"ns=0 fields={2*(r['n']+2)}"
 assert Path(r['log']+'.exit').read_text(encoding='utf-8').strip()=='0'
for p in Path(__file__).parent.glob('*.py'):input_hashes[str(p)]=sha(p)
result=dict(extended_positive=len(extended),prepared=prepared,timing=summary,tables=tables,instructions=evidence,source_hashes=input_hashes)
(P/'verified.json').write_text(json.dumps(result,indent=2),encoding='utf-8')
print(json.dumps(dict(prepared=prepared,timing=summary),indent=2));print('PASS immutable hashes, native logs, mutation controls, orders, medians and reachable vector-code evidence')
