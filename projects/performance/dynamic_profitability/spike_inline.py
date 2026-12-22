"""IR-only spike: identify inliner cost and guard/copy profitability before compiler edits."""
from pathlib import Path
import argparse,hashlib,json,os,re,statistics,subprocess
ROOT=Path(__file__).resolve().parents[3]
BASE=ROOT/'projects/performance/dynamic_slices/target/delivery'
OUT=ROOT/'projects/performance/dynamic_profitability/target/spike_inline'
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def command(args,log,env=None,expected=0):
 assert not log.exists(),log
 p=subprocess.run([str(a) for a in args],capture_output=True,env=env,timeout=300)
 log.write_bytes(p.stdout+p.stderr);Path(str(log)+'.exit').write_text(str(p.returncode),encoding='utf-8')
 assert p.returncode==expected,(log,p.returncode,p.stderr[-1200:]);return p.stdout.decode('utf-8').replace('\r','')
def outline_predicate(ir,threshold):
 start=ir.index('dlv0_guard:\n');end=ir.index('\nbb1:',start)
 lines=ir[start+len('dlv0_guard:\n'):end].splitlines();branch=next(l for l in lines if l.lstrip().startswith('br i1'))
 keep=[];math=[];types={'%t0':'i64'}
 for l in lines:
  if l==branch or not l.strip():continue
  if ' = load ' in l:
   keep.append(l);name=l.strip().split(' = ')[0]
   types[name]='{ ptr, i64 }' if 'load { ptr, i64 }' in l else 'ptr' if 'load ptr' in l else None
   assert types[name],l
  else:math.append(l.split(', !dbg')[0])
 defined={m.group(1) for l in math if (m:=re.match(r'\s*(%[\w.]+) =',l))}
 used={v for l in math for v in re.findall(r'%[\w.]+',l)}
 params=sorted(used-defined)
 for p in params:
  if p.startswith('%l'):types[p]='ptr'
  assert p in types,p
 result=re.search(r'br i1 (%[\w.]+),',branch).group(1)
 debug=branch[branch.index(', !dbg'):] if ', !dbg' in branch else ''
 args=', '.join(types[p]+' '+p for p in params)
 call='  %dlv_predicate = call i1 @tn_dlv_predicate_spike('+args+')'+debug
 replacement='dlv0_guard:\n'+'\n'.join(keep+[call,branch.replace(result,'%dlv_predicate')])+'\n'
 ir=ir[:start]+replacement+ir[end:]
 ir=ir.replace('icmp ne i64 %t0, 0',f'icmp uge i64 %t0, {threshold}',1)
 # Give the bounded wrapper a hint, while leaving the final cost decision to LLVM.
 f=ir.rfind('define ',0,ir.index('dlv0_guard:'));e=ir.index('\n',f)
 ir=ir[:f]+ir[f:e].replace(' !dbg ',' alwaysinline !dbg ')+ir[e:]
 return ir+'\ndefine internal i1 @tn_dlv_predicate_spike('+args+') noinline nounwind nosync willreturn memory(none) {\nentry:\n'+'\n'.join(math)+'\n  ret i1 '+result+'\n}\n'

def prepare():
 OUT.mkdir(parents=True,exist_ok=False);manifest={'hashes':{str(Path(__file__)):sha(__file__)},'bins':{}}
 support=BASE/'support.o'
 for kind in ('f32','f64'):
  for mem in ('gc','no_gc'):
   runtime=list((BASE/('rt-'+mem)).glob('*.o'));assert len(runtime)==1,runtime
   off=(BASE/f'{kind}-{mem}-0.ll').read_text(encoding='utf-8');on=(BASE/f'{kind}-{mem}-1.ll').read_text(encoding='utf-8')
   for p in (support,runtime[0],BASE/f'{kind}-{mem}-0.ll',BASE/f'{kind}-{mem}-1.ll'):manifest['hashes'][str(p)]=sha(p)
   for variant in ('off','stock','always','packed32','packed64','packed128','packed256'):
    ir=off if variant=='off' else on
    if variant in ('hint','always'):
     guard=ir.index('dlv0_guard:');f=ir.rfind('define ',0,guard);end=ir.index('\n',f)
     line=ir[f:end];assert 'noinline' not in line
     ir=ir[:f]+line.replace(' !dbg ',(' inlinehint' if variant=='hint' else ' alwaysinline')+' !dbg ')+ir[end:]
    if variant.startswith('packed'):ir=outline_predicate(ir,int(variant.removeprefix('packed')))
    key=f'{kind}-{mem}-{variant}';ll=OUT/(key+'.ll');ll.write_bytes(ir.encode('utf-8'));exe=OUT/(key+'.exe');opt=OUT/(key+'-optimized.ll')
    command(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-Rpass=inline','-Rpass-missed=inline','-S','-emit-llvm',ll,'-o',opt],OUT/(key+'-opt.log'))
    optimized=opt.read_text(encoding='utf-8')
    assert ('fmul <' in optimized)==(variant!='off'),key
    command(['clang','-O2','-ffp-contract=off',ll,runtime[0],support,'-o',exe],OUT/(key+'-link.log'))
    manifest['bins'][key]={'exe':str(exe),'sha256':sha(exe),'ll':sha(ll),'optimized':sha(opt)}
    for n,overlap in ((0,0),(1,0),(17,0),(33,0),(65,0),(4097,0),(262145,0),(17,1)):
     env={**os.environ,'DB_N':str(n),'DB_ROUNDS':'3','DB_OVERLAP':str(overlap),'DB_TIMING':'0','DB_MUTATE':'0'}
     text=command([exe],OUT/f'{key}-check-{n}-{overlap}.log',env);assert text==f'ns=0 fields={2*(n+2)}\n',text
    env={**os.environ,'DB_N':'17','DB_ROUNDS':'3','DB_OVERLAP':'0','DB_TIMING':'0','DB_MUTATE':'1'}
    command([exe],OUT/f'{key}-mutation.log',env,75)
 OUT.joinpath('manifest.json').write_text(json.dumps(manifest,indent=2),encoding='utf-8');print('prepared',len(manifest['bins']),'IR-only prototype binaries',flush=True)

def measure():
 m=json.loads((OUT/'manifest.json').read_text(encoding='utf-8'));assert all(sha(p)==h for p,h in m['hashes'].items());samples=[]
 variants=('stock','always','packed32','packed64','packed128','packed256')
 for kind in ('f32','f64'):
  for mem in ('gc','no_gc'):
   for n,rounds,overlap in ((0,2000000,0),(1,1000000,0),(17,250000,0),(65,100000,0),(4097,1024,0),(262145,32,0),(17,100000,1)):
    env={**os.environ,'DB_N':str(n),'DB_ROUNDS':str(rounds),'DB_OVERLAP':str(overlap),'DB_TIMING':'1','DB_MUTATE':'0'}
    for variant in variants:
     values={'off':[],'on':[]}
     for block in range(4):
      for pos,arm in enumerate(('off','on','on','off') if block%2==0 else ('on','off','off','on')):
       key=f'{kind}-{mem}-'+('off' if arm=='off' else variant);exe=m['bins'][key]['exe'];assert sha(exe)==m['bins'][key]['sha256']
       tag=f'{kind}-{mem}-{n}-{overlap}-{variant}-b{block}-p{pos}'
       text=command([exe],OUT/(tag+'.log'),env);r=re.fullmatch(r'ns=(\d+) fields=(\d+)\s*',text);assert r,text
       ns,fields=map(int,r.groups());assert ns>0 and fields==2*(n+2)
       values[arm].append(ns);samples.append({'kind':kind,'memory':mem,'n':n,'rounds':rounds,'overlap':overlap,'variant':variant,'block':block,'position':pos,'arm':arm,'ns':ns})
     print(kind,mem,n,overlap,variant,round(statistics.median(values['off'])/statistics.median(values['on']),3),flush=True)
     OUT.joinpath('pilot-samples.json').write_text(json.dumps(samples,indent=2),encoding='utf-8')
 assert all(sha(p)==h for p,h in m['hashes'].items())
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);a=p.parse_args();globals()[a.action]()
