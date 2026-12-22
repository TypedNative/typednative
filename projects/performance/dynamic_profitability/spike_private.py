"""IR-only probe of removing compiler-created exposure of private stack values."""
from pathlib import Path
import re,json,os
from spike import command,sha,BASE,ROOT
from spike_packed import outline_predicate
from spike_fast import fast_outline
OUT=ROOT/'projects/performance/dynamic_profitability/target/spike_private'
def prune(ir):
 start=ir.index('dlv0_guard:\n');end=ir.index('\nbb1:',start);lines=ir[start:end].splitlines();tainted=set();out=[]
 for l in lines:
  m=re.match(r'\s*(%[\w.]+) = (.*)',l)
  if not m:out.append(l);continue
  name,rhs=m.groups();uses=set(re.findall(r'%[\w.]+',rhs))
  if re.match(r'ptrtoint ptr %l[123] to i64',rhs):tainted.add(name);continue
  if rhs.startswith('and i1 '):
   for old in uses&tainted:l=re.sub(re.escape(old)+r'\b','true',l)
  elif uses&tainted:tainted.add(name);continue
  out.append(l)
 result=ir[:start]+'\n'.join(out)+'\n'+ir[end:]
 assert not any(re.search(r'ptrtoint ptr %l'+str(n)+r'\b',result[start:result.index('\nbb1:',start)]) for n in (1,2,3))
 return result

def prepare():
 OUT.mkdir(parents=True,exist_ok=False);m={'hashes':{str(Path(__file__)):sha(__file__)},'bins':{}}
 for kind in ('f32','f64'):
  for mem in ('gc','no_gc'):
   runtime=list((BASE/('rt-'+mem)).glob('*.o'));assert len(runtime)==1
   on=(BASE/f'{kind}-{mem}-1.ll').read_text(encoding='utf-8');support=BASE/'support.o'
   for p in (runtime[0],support,BASE/f'{kind}-{mem}-1.ll'):m['hashes'][str(p)]=sha(p)
   for variant in ('prune32','prune64','prune128','prune256','prunepred128','prunefast128'):
    raw=prune(on)
    if variant.startswith('prunepred'):raw=outline_predicate(raw,128)
    elif variant.startswith('prunefast'):raw=fast_outline(raw,128)
    else:raw=raw.replace('icmp ne i64 %t0, 0',f'icmp uge i64 %t0, {int(variant.removeprefix("prune"))}',1)
    key=f'{kind}-{mem}-{variant}';ll=OUT/(key+'.ll');ll.write_bytes(raw.encode());exe=OUT/(key+'.exe');opt=OUT/(key+'-optimized.ll')
    command(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-Rpass=inline','-Rpass-missed=inline','-S','-emit-llvm',ll,'-o',opt],OUT/(key+'-opt.log'))
    ir=opt.read_text(encoding='utf-8');assert 'fmul <' in ir and 'fadd <' in ir
    command(['clang','-O2','-ffp-contract=off',ll,runtime[0],support,'-o',exe],OUT/(key+'-link.log'))
    m['bins'][key]={'exe':str(exe),'sha256':sha(exe),'ll':sha(ll),'optimized':sha(opt)}
    for n,overlap in ((0,0),(1,0),(17,0),(33,0),(65,0),(4097,0),(262145,0),(17,1)):
     env={**os.environ,'DB_N':str(n),'DB_ROUNDS':'3','DB_OVERLAP':str(overlap),'DB_TIMING':'0','DB_MUTATE':'0'}
     text=command([exe],OUT/f'{key}-check-{n}-{overlap}.log',env);assert text==f'ns=0 fields={2*(n+2)}\n',text
    command([exe],OUT/f'{key}-mutation.log',{**env,'DB_N':'17','DB_OVERLAP':'0','DB_MUTATE':'1'},75)
 OUT.joinpath('manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8');print('prepared',len(m['bins']),'private-stack proof IR prototypes',flush=True)
if __name__=='__main__':prepare()
