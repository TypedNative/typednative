"""General effects/bounds/helper workloads; identical sources and independent C fields."""
from pathlib import Path
import argparse,json,hashlib,os,re,statistics,subprocess
HERE=Path(__file__).resolve().parent;ROOT=HERE.parents[2]
OLD=ROOT/'reports/effects-bounds-loops/tn-baseline.exe';NEW=ROOT/'reports/effects-bounds-loops/tn-candidate.exe'
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def run(cmd,log,env=None,expected=0):
 assert not log.exists(),log
 p=subprocess.run(list(map(str,cmd)),env=env,capture_output=True,timeout=180);log.write_bytes(p.stdout+p.stderr);Path(str(log)+'.exit').write_text(str(p.returncode),encoding='utf-8');assert p.returncode==expected,(log,p.returncode,p.stderr[-1300:]);return p.stdout.decode('utf-8').replace('\r','')
def source(kind,family):
 bits=32 if kind=='f32' else 64;size=bits//8
 common=f'''extern(native) function gp_prepare(kind:usize):usize;
extern(native) function gp_rounds():usize;extern(native) function gp_cap():usize;
extern(native) function gp_src():usize;extern(native) function gp_dst():usize;
extern(native) function gp_barrier():void;extern(native) function gp_now():u64;
extern(native) function gp_finish():usize;extern(native) function gp_mutate():usize;
function leaf(read x:{kind}):{kind}{{return x*0.5+0.125;}}
function bridge(read x:{kind}):{kind}{{return leaf(x);}}
'''
 if family=='static':
  return common+f'''extern(native) function gp_seed_a{bits}(i:usize):{kind};extern(native) function gp_seed_b{bits}(i:usize):{kind};
extern(native) function gp_audit{bits}(i:usize,a:{kind},b:{kind}):void;extern(native) function gp_finish_static():usize;
function main():void{{let n=gp_prepare({size});let rounds=gp_rounds();let a:[{kind};4099]=[0.0;4099];let b:[{kind};4099]=[0.0;4099];let j:usize=0;while(j<4099){{a[j]=gp_seed_a{bits}(j);b[j]=gp_seed_b{bits}(j);j=j+1;}}
let start=gp_now();let r:usize=0;while(r<rounds){{let i:usize=0;while(i<4097){{b[i]=bridge(a[i]);i=i+1;}}gp_barrier();r=r+1;}}let elapsed=gp_now()-start;
if(gp_mutate()!=0){{a[0]=a[0]+1.0;a[1]=a[1]-1.0;}}let k:usize=0;while(k<4099){{gp_audit{bits}(k,a[k],b[k]);k=k+1;}}let fields=gp_finish_static();print("ns=");print(elapsed);print(" fields=");println(fields);}}
'''
 body='dst[i]=bridge(src[i]);'
 if family=='rw':body='let x=dst[i];dst[i]=bridge(x);'
 if family=='views':
  common+=f'''function sample(read s:Slice<{kind}>,read i:usize):{kind}{{return s[i]*0.5+0.125;}}
function sampled(read s:Slice<{kind}>,read i:usize):{kind}{{return sample(s,i);}}
'''
  body='let a=src[i];let t=sampled(src,i);let b=src[i];dst[i]=a*0.25+t+b*0.25;'
 if family=='dynamic':
  common+=f'''function kernel(write dst:Slice<{kind}>,read src:Slice<{kind}>,read n:usize):void{{let i:usize=0;while(i<n){{{body}i=i+1;}}}}
''';work='if(n<=1){kernel(write dst,src,n);}else{kernel(write dst,src,n);}'
 else:work='let i:usize=0;while(i<n){'+body+'i=i+1;}'
 return common+f'''trusted function main():void{{let n=gp_prepare({size});let rounds=gp_rounds();let cap=gp_cap();let src=from_raw_parts(Ptr<{kind}>.from_address(gp_src()),cap);let dst=from_raw_parts(Ptr<{kind}>.from_address(gp_dst()),cap);
let r:usize=0;let start=gp_now();while(r<rounds){{{work}gp_barrier();r=r+1;}}let elapsed=gp_now()-start;let fields=gp_finish();print("ns=");print(elapsed);print(" fields=");println(fields);}}
'''
def execute(out,key,b,n,rounds,overlap,tag,timing=False,mutate=False):
 family=key.split('-')[1];env={**os.environ,'GP_N':str(n),'GP_ROUNDS':str(rounds),'GP_FAMILY':str({'dynamic':0,'rw':1,'views':2,'static':3}[family]),'GP_OVERLAP':str(overlap),'GP_TIMING':str(int(timing)),'GP_MUTATE':str(int(mutate))}
 text=run([b['exe']],out/(tag+'.log'),env,75 if mutate else 0)
 if mutate:return None
 m=re.fullmatch(r'ns=(\d+) fields=(\d+)\s*',text);assert m,text;ns,fields=map(int,m.groups());assert fields==2*(n+2) and (ns>0)==timing;return dict(key=key,n=n,rounds=rounds,overlap=overlap,ns=ns,fields=fields)
def prepare(out):
 out.mkdir(parents=True,exist_ok=False);obj=out/'support.o';run(['clang','-O2','-ffp-contract=off','-Wall','-Wextra','-Werror','-D_CRT_SECURE_NO_WARNINGS','-c',HERE/'support.c','-o',obj],out/'support-build.log')
 m={'hashes':{str(p):sha(p) for p in (Path(__file__),HERE/'support.c',obj,OLD,NEW)},'bins':{},'checks':[],'negative':0}
 for kind in ('f32','f64'):
  for family in ('rw','views','static','dynamic'):
   src=out/f'{kind}_{family}.tn';src.write_text(source(kind,family),encoding='utf-8');m['hashes'][str(src)]=sha(src)
   for opt in ('O0','O2'):
    for mem in ('gc','no_gc'):
     for arm,compiler in (('old',OLD),('new',NEW)):
      key=f'{kind}-{family}-{opt}-{mem}-{arm}';exe=out/(key+'.exe');env={**os.environ,'TN_EXPERIMENTAL_BOUNDS_CHECKS':'1' if family in ('rw','views') else '0','TN_EXPERIMENTAL_DYNAMIC_LOOPS':'1' if family=='dynamic' else '0','TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_INCR_DIR':str(out/'cache'),'TN_RUNTIME_CACHE_DIR':str(out/('rt-'+mem))}
      result=run([compiler,'build','-'+opt,'--emit-llvm','--emit-mir',src,'--link',obj,'-o',exe]+(['--no-gc'] if mem=='no_gc' else []),out/(key+'-build.log'),env);raw=result[result.index('; ModuleID'):].replace('\r\n','\n').rstrip('\n')+'\n';ll=out/(key+'.ll');ll.write_bytes(raw.encode());b={'exe':str(exe),'sha256':sha(exe),'ir':sha(ll),'guards':raw.count('call void @tn_bounds_check('),'copies':raw.count('_guard:')};m['bins'][key]=b
      if opt=='O2':
       optimized=out/(key+'-optimized.ll');run(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-Rpass=inline','-Rpass-missed=inline','-S','-emit-llvm',ll,'-o',optimized],out/(key+'-opt.log'));op=optimized.read_text(encoding='utf-8');b['optimized']=sha(optimized);b['vector']=('fmul <' in op and 'fadd <' in op)
      cases=[(4097,0)] if family=='static' else [(n,o) for n in (0,1,17,4097) for o in ((0,1) if family=='dynamic' else (0,))]
      for n,o in cases:m['checks'].append(execute(out,key,b,n,3,o,key+f'-check-{n}-{o}'))
      execute(out,key,b,4097 if family=='static' else 17,3,0,key+'-mutation',mutate=True);m['negative']+=1
 for key,b in m['bins'].items():
  if key.endswith('-new'):
   old=m['bins'][key[:-3]+'old']
   if '-rw-' in key or '-views-' in key:assert b['guards']<old['guards'],(key,b,old)
   if '-O2-' in key and ('-static-' in key or '-dynamic-' in key):assert b['vector'] and not old['vector'],key
 (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8');print('PASS preparation',len(m['bins']),'builds',len(m['checks']),'positive',m['negative'],'negative controls',flush=True)
def measure(out):
 m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(sha(p)==h for p,h in m['hashes'].items());dest=out/'timing';dest.mkdir(exist_ok=False);rows=[];summary=[]
 for kind in ('f32','f64'):
  for mem in ('gc','no_gc'):
   for family in ('rw','views','static','dynamic'):
    cases=[(4097,1024,0)] if family!='dynamic' else [(0,1000000,0),(1,1000000,0),(17,100000,0),(4097,1024,0),(65,100000,1)]
    for n,rounds,o in cases:
     for block in range(8):
      for pos,arm in enumerate(('old','new','new','old') if block%2==0 else ('new','old','old','new')):
       key=f'{kind}-{family}-O2-{mem}-{arm}';b=m['bins'][key];assert sha(b['exe'])==b['sha256'];tag=f'{kind}-{family}-{mem}-{n}-{o}-b{block}-p{pos}';r=execute(dest,key,b,n,rounds,o,tag,True);r.update(kind=kind,family=family,memory=mem,arm=arm,block=block,position=pos,log=str(dest/(tag+'.log')));rows.append(r)
     selected=[r for r in rows if (r['kind'],r['family'],r['memory'],r['n'],r['overlap'])==(kind,family,mem,n,o)];med={a:statistics.median(r['ns'] for r in selected if r['arm']==a) for a in ('old','new')};ratio=med['old']/med['new'];summary.append(dict(kind=kind,family=family,memory=mem,n=n,overlap=o,ratio=ratio));print(kind,family,mem,n,o,round(ratio,3),flush=True);(dest/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');(dest/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
 assert all(sha(p)==h for p,h in m['hashes'].items());print('PASS',len(rows),'timed checked samples',flush=True)
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path);a=p.parse_args();globals()[a.action](a.out.resolve())
