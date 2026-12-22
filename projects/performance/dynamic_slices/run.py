"""Immutable same-compiler flag0/1 comparison; independent full-field C oracle."""
import argparse,hashlib,json,os,re,statistics,subprocess
from pathlib import Path
HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def run(cmd,log,env=None,expected=0):
    assert not log.exists(),log
    p=subprocess.run([str(x) for x in cmd],env=env,capture_output=True,text=True,encoding='utf-8',errors='replace',timeout=600)
    log.write_text(p.stdout+p.stderr,encoding='utf-8');Path(str(log)+'.exit').write_text(str(p.returncode),encoding='utf-8')
    assert p.returncode==expected,(log,p.returncode,p.stderr[-1500:])
    return p.stdout

def source(kind):return f'''extern(native) function db_prepare(kind:usize):usize;
extern(native) function db_rounds():usize;
extern(native) function db_capacity():usize;
extern(native) function db_src():usize;
extern(native) function db_dst():usize;
extern(native) function db_barrier():void;
extern(native) function db_now():u64;
extern(native) function db_finish():u64;
function kernel(write dst:Slice<{kind}>,read src:Slice<{kind}>,read n:usize):void {{
 let i:usize=0;while(i<n){{dst[i]=src[i]*0.5+0.125;i=i+1;}}
}}
trusted function main():void {{
 let n=db_prepare({4 if kind=='f32' else 8});let rounds=db_rounds();let cap=db_capacity();let a=db_src();let b=db_dst();
 let src=from_raw_parts(Ptr<{kind}>.from_address(a),cap-1);
 let dst=from_raw_parts(Ptr<{kind}>.from_address(b),cap-1);
 let r:usize=0;let start=db_now();while(r<rounds){{kernel(write dst,src,n);db_barrier();r=r+1;}}
 let elapsed=db_now()-start;let fields=db_finish();print("ns=");print(elapsed);print(" fields=");println(fields);
}}
'''
def execute(out,key,entry,n,rounds,overlap,tag,timing=False,mutate=False):
    env={**os.environ,'DB_N':str(n),'DB_ROUNDS':str(rounds),'DB_OVERLAP':str(overlap),'DB_TIMING':str(int(timing)),'DB_MUTATE':str(int(mutate))}
    text=run([entry['exe']],out/(tag+'.log'),env,75 if mutate else 0)
    if mutate:return None
    m=re.fullmatch(r'ns=(\d+) fields=(\d+)\s*',text);assert m,text
    ns,fields=map(int,m.groups());assert fields==2*(n+2) and (ns>0)==timing
    return {'key':key,'n':n,'rounds':rounds,'overlap':overlap,'ns':ns,'fields':fields}

def prepare(out,compiler):
    out.mkdir(parents=True,exist_ok=False)
    m={'hashes':{str(p):sha(p) for p in [Path(__file__),HERE/'support.c',compiler]},'bins':{},'checks':[],'negative':0}
    obj=out/'support.o';run(['clang','-O2','-ffp-contract=off','-Wall','-Wextra','-Werror','-D_CRT_SECURE_NO_WARNINGS','-c',HERE/'support.c','-o',obj],out/'support-build.log');m['hashes'][str(obj)]=sha(obj)
    for kind in ('f32','f64'):
        src=out/(kind+'.tn');src.write_text(source(kind),encoding='utf-8');m['hashes'][str(src)]=sha(src)
        for mem in ('gc','no_gc'):
            for mode in ('0','1'):
                key=f'{kind}-{mem}-{mode}';exe=out/(key+'.exe')
                env={**os.environ,'TN_EXPERIMENTAL_DYNAMIC_LOOPS':mode,'TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_INCR_DIR':str(out/'cache'),'TN_RUNTIME_CACHE_DIR':str(out/('rt-'+mem))}
                cmd=[compiler,'build','-O2','--emit-llvm','--emit-mir',src,'--link',obj,'-o',exe]
                if mem=='no_gc':cmd+=['--no-gc']
                text=run(cmd,out/(key+'-build.log'),env)
                raw=text[text.index('; ModuleID'):];ll=out/(key+'.ll');ll.write_text(raw,encoding='utf-8')
                optimized=out/(key+'-optimized.ll');run(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-S','-emit-llvm',ll,'-o',optimized],out/(key+'-opt.log'))
                opt=optimized.read_text(encoding='utf-8');assert ('fmul <' in opt)==(mode=='1') and ('fadd <' in opt)==(mode=='1')
                m['bins'][key]={'exe':str(exe),'sha256':sha(exe),'raw_ir':sha(ll),'optimized_ir':sha(optimized)}
                for n in (0,1,3,17,65,4097,262145):
                    for overlap in (0,1):m['checks'].append(execute(out,key,m['bins'][key],n,3,overlap,f'{key}-check-{n}-{overlap}'))
                execute(out,key,m['bins'][key],17,3,0,f'{key}-mutation',mutate=True);m['negative']+=1
    (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8')
    print('prepared',len(m['checks']),'positive',m['negative'],'mutation rejections',flush=True)

def measure(out):
    m=json.loads((out/'manifest.json').read_text(encoding='utf-8'))
    assert all(sha(Path(p))==h for p,h in m['hashes'].items())
    assert all(sha(v['exe'])==v['sha256'] for v in m['bins'].values())
    workloads=[(0,2000000,0),(1,1000000,0),(17,250000,0),(4097,1024,0),(262145,32,0),(17,100000,1)]
    samples=[]
    for kind in ('f32','f64'):
        for mem in ('gc','no_gc'):
            for n,rounds,overlap in workloads:
                stem=f'{kind}-{mem}-{n}-{overlap}'
                for mode in ('0','1'):execute(out,stem,m['bins'][f'{kind}-{mem}-{mode}'],n,rounds,overlap,stem+'-warm-'+mode,timing=True)
                for block in range(8):
                    for position,mode in enumerate(('0','1','1','0') if block%2==0 else ('1','0','0','1')):
                        sample=execute(out,stem,m['bins'][f'{kind}-{mem}-{mode}'],n,rounds,overlap,f'{stem}-b{block}-p{position}',timing=True)
                        sample.update(mode=mode,block=block,position=position);samples.append(sample)
                print(stem,flush=True)
    (out/'samples.json').write_text(json.dumps(samples,indent=2),encoding='utf-8')
    summary=[]
    for stem in dict.fromkeys(s['key'] for s in samples):
        selected=[s for s in samples if s['key']==stem];med={mode:statistics.median(s['ns'] for s in selected if s['mode']==mode) for mode in ('0','1')}
        ratios=[]
        for block in range(8):
            b=[s for s in selected if s['block']==block];ratios.append(statistics.median(s['ns'] for s in b if s['mode']=='0')/statistics.median(s['ns'] for s in b if s['mode']=='1'))
        summary.append({'key':stem,'off_ns':med['0'],'on_ns':med['1'],'ratio':med['0']/med['1'],'favorable_blocks':sum(r>1 for r in ratios),'block_min':min(ratios),'block_max':max(ratios)})
    (out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
    assert all(sha(Path(p))==h for p,h in m['hashes'].items())
    print(json.dumps(summary,indent=2),flush=True)

if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('output',type=Path);p.add_argument('--compiler',type=Path);a=p.parse_args();out=a.output.resolve()
    if a.action=='prepare':prepare(out,a.compiler.resolve())
    else:measure(out)
