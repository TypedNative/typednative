"""Same-source native placement and two-level owner destination compiler cohorts."""
from pathlib import Path
import argparse, hashlib, json, os, re, statistics, subprocess

HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
PINS={'baseline':ROOT/'reports/native-aggregate-54/tn-baseline.exe',
      'stage5':ROOT/'reports/native-aggregate-54/tn-stage5.exe',
      'candidate':ROOT/'reports/native-aggregate-54/tn-candidate.exe'}
def sha(path):return hashlib.sha256(Path(path).read_bytes()).hexdigest()
def run(cmd,log,env=None,expected=0):
    assert not log.exists(),log
    p=subprocess.run(list(map(str,cmd)),env=env,capture_output=True,timeout=180)
    log.write_bytes(p.stdout+p.stderr);Path(str(log)+'.exit').write_text(str(p.returncode),encoding='utf-8')
    assert p.returncode==expected,(log,p.returncode,p.stderr[-1800:])
    return p.stdout.decode('utf-8').replace('\r','')
def source(family,kind,counted):
    width=4 if kind=='f32' else 8
    common=f'''extern(native) function p_prepare(bytes:usize):usize;extern(native) function p_rounds():usize;extern(native) function p_now():u64;extern(native) function p_finish():usize;extern(native) function p_barrier():void;
'''
    before='';after=''
    if counted:
        common+='import core.mem;\n';before='let ac=mem.alloc_count();let fc=mem.free_count();'
        after='print(" alloc=");print(mem.alloc_count()-ac);print(" free=");print(mem.free_count()-fc);'
    if family.startswith('native'):
        common+=f'''extern(native) function p_input():usize;extern(native) function p_output():usize;
function affine(read x:vec<{kind},4>):vec<{kind},4>{{return x*0.5+0.125;}}
'''
        entries=','.join(f'a.{row}+{col}.0' for col in range(4) for row in ('x','y','z','w'))
        value=f'mat<{kind},4,4>({entries})'
        body=f'let result={value};return result;' if family=='native_named' else f'return {value};'
        common+=f'''function factory(read x:{kind}):mat<{kind},4,4>{{let a=affine(vec<{kind},4>(x,x+1.0,x+2.0,x+3.0));{body}}}
trusted function main():void{{let n=p_prepare({width});let rounds=p_rounds();let src=from_raw_parts(Ptr<{kind}>.from_address(p_input()),n+2);let dst=from_raw_parts(Ptr<mat<{kind},4,4>>.from_address(p_output()),n+2);{before}let start=p_now();let r:usize=0;while(r<rounds){{let i:usize=0;while(i<n){{dst[i]=factory(src[i]);i=i+1;}}p_barrier();r=r+1;}}let elapsed=p_now()-start;let fields=p_finish();print("ns=");print(elapsed);print(" fields=");print(fields);{after}println("");}}
'''
    else:
        count=126 if family=='owner4k' else 510
        common+=f'''import alloc.array;
extern(native) function p_seed(i:usize):u64;extern(native) function p_owner(pad:usize,rows:usize,extra:usize,x:u64):void;
struct Owner{{rows:array.Array<u64>,pad:[[u64;4];{count}],extra:array.Array<u64>,}}
function factory(read x:u64):Owner{{let rows=array.Array<u64>.with_capacity(1);rows.push(x);return Owner(rows,[[x+1;4];{count}],array.Array<u64>.with_capacity(1));}}
trusted function main():void{{let n=p_prepare(8);let rounds=p_rounds();{before}let start=p_now();let r:usize=0;while(r<rounds){{let i:usize=0;while(i<n){{let x=p_seed(i);{{let value=factory(x);p_owner(address_of(value.pad),address_of(value.rows),address_of(value.extra),x);}}i=i+1;}}p_barrier();r=r+1;}}let elapsed=p_now()-start;let fields=p_finish();print("ns=");print(elapsed);print(" fields=");print(fields);{after}println("");}}
'''
    return common
def env_for(out,family,n,rounds,timing=False,mutate=False):
    env={**os.environ,'P_N':str(n),'P_ROUNDS':str(rounds),'P_FAMILY':str(int(family.startswith('owner'))),
         'P_PAD':str(126 if family=='owner4k' else 510),'P_TIMING':str(int(timing)), 'P_MUTATE':str(int(mutate))}
    env.pop('TN_GC_THRESHOLD',None)
    if not timing:env['TN_GC_THRESHOLD']='1'
    return env
def execute(out,key,b,n,rounds,tag,timing=False,mutate=False):
    family=b['family'];text=run([b['exe']],out/(tag+'.log'),env_for(out,family,n,rounds,timing,mutate),75 if mutate else 0)
    if mutate:return None
    match=re.fullmatch(r'ns=(\d+) fields=(\d+)(?: alloc=(\d+) free=(\d+))?\s*',text);assert match,text
    ns,fields=map(int,match.group(1,2));assert (ns>0)==timing
    expected_fields=(7 if timing else (504 if family=='owner4k' else 2040)+5)*n*rounds if family.startswith('owner') else 17*(n+2)
    assert fields==expected_fields,(key,fields,expected_fields)
    if b['profile']=='counted':
        alloc,free=map(int,match.group(3,4));expected=(2*n*rounds if family.startswith('owner') else n*rounds if family=='native_named' and b['arm']=='old' else 0)
        assert alloc==expected and free==(alloc if b['memory']=='no_gc' else 0),(key,alloc,free,expected)
    return dict(key=key,n=n,rounds=rounds,ns=ns,fields=fields)
def prepare(out):
    out.mkdir(parents=True,exist_ok=False);obj=out/'support.o'
    run(['clang','-O2','-ffp-contract=off','-Wall','-Wextra','-Werror','-D_CRT_SECURE_NO_WARNINGS','-c',HERE/'support.c','-o',obj],out/'support-build.log')
    m={'hashes':{str(p):sha(p) for p in (Path(__file__),HERE/'support.c',obj,*PINS.values())},'bins':{},'checks':[],'negative':0}
    for family in ('native_named','native_direct','owner4k','owner16k'):
      for kind in (('f32','f64') if family.startswith('native') else ('u64',)):
       for opt in ('O0','O2'):
        for mem in ('gc','no_gc'):
         for profile in ('stock','counted'):
          src=out/f'{family}_{kind}_{profile}.tn'
          if not src.exists():src.write_text(source(family,kind,profile=='counted'),encoding='utf-8');m['hashes'][str(src)]=sha(src)
          for arm in ('old','new'):
           compiler=PINS['candidate'] if arm=='new' else PINS['baseline'] if family.startswith('native') else PINS['stage5']
           key=f'{family}-{kind}-{opt}-{mem}-{profile}-{arm}';exe=out/(key+'.exe');env={**os.environ,'TN_EXPERIMENTAL_OWNER_SLOTS':'1' if family.startswith('owner') else '0','TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_EXPERIMENTAL_DYNAMIC_LOOPS':'0','TN_INCR_DIR':str(out/'cache'),'TN_RUNTIME_CACHE_DIR':str(out/('runtime-'+mem+'-'+profile))}
           text=run([compiler,'build','-'+opt,'--emit-llvm',src,'--link',obj,'-o',exe]+(['--no-gc'] if mem=='no_gc' else []),out/(key+'-build.log'),env)
           ll=out/(key+'.ll');ll.write_text(text[text.index('; ModuleID'):],encoding='utf-8')
           b=dict(exe=str(exe),sha256=sha(exe),ir=sha(ll),family=family,kind=kind,opt=opt,memory=mem,profile=profile,arm=arm)
           m['bins'][key]=b
           if family.startswith('owner'):assert ('call void @tn_i4_slot_v1_' in text)==(arm=='new'),key
           for n in (0,1,17,257):m['checks'].append(execute(out,key,b,n,3,key+f'-check-{n}'))
           execute(out,key,b,17,3,key+'-mutation',mutate=True);m['negative']+=1
    (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8')
    print('PASS preparation',len(m['bins']),'builds',len(m['checks']),'positives',m['negative'],'mutations',flush=True)
def measure(out):
    m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(sha(p)==h for p,h in m['hashes'].items());dest=out/'timing';dest.mkdir(exist_ok=False);rows=[];summary=[]
    cases=[(f,k,mem) for f in ('native_named','native_direct','owner4k','owner16k') for k in (('f32','f64') if f.startswith('native') else ('u64',)) for mem in ('gc','no_gc')]
    for family,kind,mem in cases:
      n,rounds=(4097,32) if family.startswith('native') else (257,16)
      for block in range(8):
       for pos,arm in enumerate(('old','new','new','old') if block%2==0 else ('new','old','old','new')):
        key=f'{family}-{kind}-O2-{mem}-stock-{arm}';b=m['bins'][key];assert sha(b['exe'])==b['sha256'];tag=f'{family}-{kind}-{mem}-b{block}-p{pos}'
        r=execute(dest,key,b,n,rounds,tag,True);r.update(family=family,kind=kind,memory=mem,arm=arm,block=block,position=pos,log=str(dest/(tag+'.log')));rows.append(r)
      rr=[r for r in rows if (r['family'],r['kind'],r['memory'])==(family,kind,mem)];med={a:statistics.median(r['ns'] for r in rr if r['arm']==a) for a in ('old','new')};s=dict(family=family,kind=kind,memory=mem,ratio=med['old']/med['new']);summary.append(s);print(s,flush=True)
      (dest/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');(dest/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
    assert all(sha(p)==h for p,h in m['hashes'].items());print('PASS',len(rows),'timed samples',flush=True)
if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path);a=p.parse_args();globals()[a.action](a.out.resolve())
