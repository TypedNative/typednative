"""Unmodified real ECS control, compiler pins shared with the caller-context study."""
from pathlib import Path
import argparse,json,os,sys,statistics,importlib.util,re
ROOT=Path(__file__).resolve().parents[3];HERE=ROOT/'projects/performance/ecs_churn'
sys.path.insert(0,str(HERE));spec=importlib.util.spec_from_file_location('ecs_study',HERE/'run.py');ec=importlib.util.module_from_spec(spec);spec.loader.exec_module(ec)
spec=importlib.util.spec_from_file_location('ctx_study',Path(__file__).with_name('run.py'));ctx=importlib.util.module_from_spec(spec);spec.loader.exec_module(ctx)
BASE=HERE/'target/owner-i4-1';OLD=ctx.OLD;NEW=ctx.NEW

def canonical(ir):
 # Bijective type-name alpha-renaming, never merging equal-layout instances.
 declarations={};rest=[]
 for line in ir.splitlines():
  m=re.match(r'^(%tn_s[0-9]+_[0-9]+) = type (.*)$',line)
  if m:declarations[m[1]]=m[2]
  else:rest.append(line)
 names={};counts={}
 def add(old):
  if old not in names:
   prefix=old.rsplit('_',1)[0];i=counts.get(prefix,0);counts[prefix]=i+1;names[old]=prefix+'_canon'+str(i)
 for old in re.findall(r'%tn_s[0-9]+_[0-9]+',"\n".join(rest)):add(old)
 for old in sorted(declarations,key=lambda n:(n.rsplit('_',1)[0],declarations[n])):add(old)
 assert len(set(names.values()))==len(names)
 def replace(text):return re.sub(r'%tn_s[0-9]+_[0-9]+',lambda m:names[m[0]],text)
 types=sorted(replace(n)+' = type '+replace(body) for n,body in declarations.items())
 return "\n".join(types+list(map(replace,rest)))+'\n'

def prepare(out):
 out.mkdir(parents=True,exist_ok=False);obj=BASE/'support.o';m={'hashes':{str(p):ctx.sha(p) for p in (Path(__file__),OLD,NEW,obj,HERE/'support.c',HERE/'run.py',HERE/'prepare.py')},'bins':{},'checks':[],'negative':0,'ir_pairs':[]}
 src=BASE/'gc-stock/bench.tn';m['hashes'][str(src)]=ctx.sha(src);m['hashes'][str(src.parent/'ecs.tn')]=ctx.sha(src.parent/'ecs.tn')
 for mem in ('gc','no_gc'):
  for flag in ('0','1'):
   for arm,compiler in (('old',OLD),('new',NEW)):
    key=f'{mem}-{flag}-{arm}';exe=out/(key+'.exe');env={**os.environ,'TN_EXPERIMENTAL_DYNAMIC_LOOPS':flag,'TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_RUNTIME_CACHE_DIR':str(out/('rt-'+mem)),'TN_INCR_DIR':str(out/'cache')}
    text=ctx.run([compiler,'build','-O2','--emit-llvm','--emit-mir',src,'--link',obj,'-o',exe]+(['--no-gc'] if mem=='no_gc' else []),out/(key+'-build.log'),env)
    raw=text[text.index('; ModuleID'):].replace('\r\n','\n').rstrip('\n')+'\n';ll=out/(key+'.ll');ll.write_bytes(raw.encode());m['bins'][key]={'exe':str(exe),'sha256':ctx.sha(exe),'raw_ir':ctx.sha(ll),'clones':raw.count('define internal void @tn_dlv_scalar_v1_')}
    for n in (0,1,17,257):
     for policy in (0,1,2,3):
      tag=f'{key}-check-{n}-{policy}';text=ctx.run([exe],out/(tag+'.log'),{**os.environ,'EC_N':str(n),'EC_ROUNDS':'3','EC_CASE':str(policy),'EC_TIMING':'0','EC_MUTATE':'0'});row=ec.parse(text,n,3);assert sum(row[k] for k in ('build_ns','plan_ns','move_ns','drop_ns'))==0;m['checks'].append(dict(key=key,n=n,policy=policy,**row))
    ctx.run([exe],out/(key+'-mutation.log'),{**os.environ,'EC_N':'17','EC_ROUNDS':'3','EC_CASE':'1','EC_TIMING':'0','EC_MUTATE':'1'},73);m['negative']+=1
   old=(out/f'{mem}-{flag}-old.ll').read_text(encoding='utf-8');new=(out/f'{mem}-{flag}-new.ll').read_text(encoding='utf-8')
   assert canonical(old)==canonical(new),(mem,flag)
   m['ir_pairs'].append(dict(memory=mem,flag=flag,raw_equal=old==new,alpha_equal=True))
 (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8');print('PASS',len(m['bins']),'ECS builds',len(m['checks']),'positive',m['negative'],'mutation controls; all IR pairs alpha-equivalent',flush=True)

def measure(out):
 m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(ctx.sha(p)==h for p,h in m['hashes'].items());dest=out/'timing';dest.mkdir(exist_ok=False);rows=[];summary=[]
 for mem in ('gc','no_gc'):
  for flag in ('0','1'):
   for policy in (1,3):
    values={'old':[],'new':[]}
    for block in range(8):
     for pos,arm in enumerate(('old','new','new','old') if block%2==0 else ('new','old','old','new')):
      key=f'{mem}-{flag}-{arm}';b=m['bins'][key];assert ctx.sha(b['exe'])==b['sha256'];log=dest/f'{mem}-{flag}-{policy}-b{block}-p{pos}.log';text=ctx.run([b['exe']],log,{**os.environ,'EC_N':'50000','EC_ROUNDS':'4','EC_CASE':str(policy),'EC_TIMING':'1','EC_MUTATE':'0'});r=ec.parse(text,50000,4);ns=sum(r[k] for k in ('build_ns','plan_ns','move_ns','drop_ns'));assert ns>0;r.update(key=key,memory=mem,flag=flag,policy=policy,arm=arm,block=block,position=pos,ns=ns,log=str(log));rows.append(r);values[arm].append(ns)
    ratio=statistics.median(values['old'])/statistics.median(values['new']);summary.append(dict(memory=mem,flag=flag,policy=policy,ratio=ratio));print(mem,flag,policy,round(ratio,3),flush=True)
    (dest/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');(dest/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
 assert all(ctx.sha(p)==h for p,h in m['hashes'].items());print('PASS',len(rows),'ECS samples',flush=True)
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path);a=p.parse_args();globals()[a.action](a.out.resolve())
