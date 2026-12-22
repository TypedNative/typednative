"""Same-source immutable compiler comparison with independent native field oracle."""
from pathlib import Path
import argparse,hashlib,json,os,re,statistics,subprocess,sys
ROOT=Path(__file__).resolve().parents[3]
sys.path.insert(0,str(ROOT/'projects/performance/dynamic_slices'))
from run import source,sha,run,execute
OLD=ROOT/'reports/experimental-attrs/tn-delivery.exe'
NEW=ROOT/'reports/dynamic-call-context/tn-candidate.exe'

def prepare(out):
 out.mkdir(parents=True,exist_ok=False)
 support=ROOT/'projects/performance/dynamic_slices/target/delivery/support.o'
 original=ROOT/'projects/performance/dynamic_slices/support.c'
 m={'hashes':{str(p):sha(p) for p in (Path(__file__),OLD,NEW,support,original,ROOT/'projects/performance/dynamic_slices/run.py')},'bins':{},'checks':[],'negative':0}
 for kind in ('f32','f64'):
  for family in ('literal0','literal1','range','unknown'):
   text=source(kind)
   replacement={'literal0':'kernel(write dst,src,0);','literal1':'kernel(write dst,src,1);','range':'if(n<=1){kernel(write dst,src,n);}else{kernel(write dst,src,n);}','unknown':'kernel(write dst,src,n);'}[family]
   text=text.replace('kernel(write dst,src,n);',replacement)
   src=out/f'{kind}_{family}.tn';src.write_text(text,encoding='utf-8');m['hashes'][str(src)]=sha(src)
   for memory in ('gc','no_gc'):
    for arm,compiler in (('old',OLD),('new',NEW)):
     key=f'{kind}-{family}-{memory}-{arm}';exe=out/(key+'.exe')
     env={**os.environ,'TN_EXPERIMENTAL_DYNAMIC_LOOPS':'1','TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_INCR_DIR':str(out/'cache'),'TN_RUNTIME_CACHE_DIR':str(out/('rt-'+memory))}
     cmd=[compiler,'build','-O2','--emit-llvm','--emit-mir',src,'--link',support,'-o',exe]+(['--no-gc'] if memory=='no_gc' else [])
     result=run(cmd,out/(key+'-build.log'),env);raw=result[result.index('; ModuleID'):].replace('\r\n','\n').rstrip('\n')+'\n';ll=out/(key+'.ll');ll.write_bytes(raw.encode())
     opt=out/(key+'-optimized.ll');run(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-Rpass=inline','-Rpass-missed=inline','-S','-emit-llvm',ll,'-o',opt],out/(key+'-opt.log'))
     assert ('define internal void @tn_dlv_scalar_v1_' in raw)==(arm=='new' and family!='unknown'),key
     m['bins'][key]={'exe':str(exe),'sha256':sha(exe),'raw_ir':sha(ll),'optimized_ir':sha(opt)}
     cases=[(0,0)] if family=='literal0' else [(1,0),(1,1)] if family=='literal1' else [(n,o) for n in (0,1,17,65,4097,262145) for o in (0,1)]
     for n,o in cases:m['checks'].append(execute(out,key,m['bins'][key],n,7,o,f'{key}-check-{n}-{o}'))
     execute(out,key,m['bins'][key],0 if family=='literal0' else 1,7,0,key+'-mutation',mutate=True);m['negative']+=1
   if family=='unknown':
    for memory in ('gc','no_gc'):assert (out/f'{kind}-{family}-{memory}-old.ll').read_bytes()==(out/f'{kind}-{family}-{memory}-new.ll').read_bytes(),(kind,memory)
 (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8');print('PASS prepare',len(m['bins']),'builds',len(m['checks']),'positive',m['negative'],'mutation controls',flush=True)

def measure(out,blocks):
 m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(sha(p)==h for p,h in m['hashes'].items())
 dest=out/('timing-'+str(blocks));dest.mkdir(exist_ok=False);samples=[];summary=[]
 for kind in ('f32','f64'):
  for memory in ('gc','no_gc'):
   for family,n,rounds,overlap in (('literal0',0,2000000,0),('literal1',1,1000000,0),('range',0,2000000,0),('range',1,1000000,0),('range',17,250000,0),('range',4097,1024,0),('range',262145,32,0),('range',65,100000,1),('unknown',1,1000000,0),('unknown',4097,1024,0)):
    values={'old':[],'new':[]}
    for block in range(blocks):
     for position,arm in enumerate(('old','new','new','old') if block%2==0 else ('new','old','old','new')):
      key=f'{kind}-{family}-{memory}-{arm}';entry=m['bins'][key];assert sha(entry['exe'])==entry['sha256']
      tag=f'{kind}-{family}-{memory}-{n}-{overlap}-b{block}-p{position}'
      row=execute(dest,key,entry,n,rounds,overlap,tag,timing=True);row.update(kind=kind,family=family,memory=memory,arm=arm,block=block,position=position,sha256=entry['sha256'],log=str(dest/(tag+'.log')));samples.append(row);values[arm].append(row['ns'])
    ratio=statistics.median(values['old'])/statistics.median(values['new']);summary.append(dict(kind=kind,family=family,memory=memory,n=n,overlap=overlap,ratio=ratio));print(kind,family,memory,n,overlap,round(ratio,3),flush=True)
    (dest/'samples.json').write_text(json.dumps(samples,indent=2),encoding='utf-8');(dest/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
 assert all(sha(p)==h for p,h in m['hashes'].items());print('PASS',len(samples),'timed checked samples')

if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path);p.add_argument('--blocks',type=int,default=8);a=p.parse_args()
 if a.action=='prepare':prepare(a.out.resolve())
 else:measure(a.out.resolve(),a.blocks)
