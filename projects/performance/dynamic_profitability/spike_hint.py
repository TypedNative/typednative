"""Private-stack guard plus ordinary inline hint: immutable IR research."""
from spike import command,sha,BASE,ROOT
from spike_private import prune
from pathlib import Path
import json,os,re
OUT=ROOT/'projects/performance/dynamic_profitability/target/spike_hint'
OUT.mkdir(parents=True,exist_ok=False)
m={'hashes':{},'bins':{}}
for p in (Path(__file__),Path(__file__).with_name('spike_private.py'),Path(__file__).with_name('spike.py')):m['hashes'][str(p)]=sha(p)
for kind in ('f32','f64'):
 for mem in ('gc','no_gc'):
  runtime=list((BASE/('rt-'+mem)).glob('*.o'));assert len(runtime)==1
  source=BASE/f'{kind}-{mem}-1.ll';support=BASE/'support.o'
  for p in (source,support,runtime[0]):m['hashes'][str(p)]=sha(p)
  for cut in (32,64,128,256):
   raw=prune(source.read_text(encoding='utf-8'))
   guard=raw.index('dlv0_guard:');start=raw.rfind('define ',0,guard);end=raw.index('\n',start)
   raw=raw[:start]+raw[start:end].replace(' !dbg ',' inlinehint !dbg ')+raw[end:]
   raw=raw.replace('icmp ne i64 %t0, 0',f'icmp uge i64 %t0, {cut}',1)
   key=f'{kind}-{mem}-hint{cut}';ll=OUT/(key+'.ll');ll.write_bytes(raw.encode());exe=OUT/(key+'.exe');opt=OUT/(key+'-optimized.ll')
   command(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-Rpass=inline','-Rpass-missed=inline','-S','-emit-llvm',ll,'-o',opt],OUT/(key+'-opt.log'))
   ir=opt.read_text(encoding='utf-8');f=re.search(r'^define [^\n]*@tn_f130\([^\n]*\{',ir,re.M);body=ir[f.end():ir.index('\n}',f.end())]
   assert 'fmul <' in body and '@tn_f129(' not in body,key
   command(['clang','-O2','-ffp-contract=off',ll,runtime[0],support,'-o',exe],OUT/(key+'-link.log'))
   m['bins'][key]={'exe':str(exe),'sha256':sha(exe),'ll':sha(ll),'optimized':sha(opt)}
   for n,overlap in ((0,0),(1,0),(17,0),(33,0),(65,0),(4097,0),(262145,0),(17,1)):
    env={**os.environ,'DB_N':str(n),'DB_ROUNDS':'3','DB_OVERLAP':str(overlap),'DB_TIMING':'0','DB_MUTATE':'0'}
    text=command([exe],OUT/f'{key}-check-{n}-{overlap}.log',env);assert text==f'ns=0 fields={2*(n+2)}\n',text
   command([exe],OUT/f'{key}-mutation.log',{**env,'DB_N':'17','DB_OVERLAP':'0','DB_MUTATE':'1'},75)
OUT.joinpath('manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8');print('prepared',len(m['bins']),'inlined and vectorized prototypes',flush=True)
