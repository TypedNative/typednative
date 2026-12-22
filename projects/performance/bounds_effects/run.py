"""Same-source bounds-check compiler comparison; native oracle is outside timing."""
import argparse,hashlib,json,os,re,statistics,struct,subprocess
from pathlib import Path
HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
PINS={'old':'25004d886e8b242728213ee9b6a99fa7568212a5c5a76695ebd44e2842ddd51c','new':'f1c37abee6fde6f9a3fdda67af97f669bebf5c96bf2ba1b35e68b52ec2ca2314'}
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
def command(cmd,log,env=None,expected=0):
    assert not log.exists(),log
    p=subprocess.run([str(v) for v in cmd],capture_output=True,text=True,encoding='utf-8',errors='replace',env=env,timeout=600)
    log.write_text(p.stdout+p.stderr,encoding='utf-8');Path(str(log)+'.exit').write_text(str(p.returncode))
    assert p.returncode==expected,(log,p.returncode,p.stderr[-1500:])
    return p.stdout

def text_bytes(p):
    r=p.read_bytes();pe=struct.unpack_from('<I',r,0x3c)[0];n=struct.unpack_from('<H',r,pe+6)[0];first=pe+24+struct.unpack_from('<H',r,pe+20)[0]
    for i in range(n):
        at=first+40*i
        if r[at:at+5]==b'.text':
            size,start=struct.unpack_from('<II',r,at+16);return r[start:start+size]
    raise AssertionError('missing native text')

def source(case):
    middle={'adjacent':'let t:usize=0;','scalar_calls':'let t=leaf(i);','opaque':'be_barrier();let t:usize=0;'}[case]
    return '''extern(native) function be_rounds():usize;
extern(native) function be_now():u64;
extern(native) function be_barrier():void;
extern(native) function be_audit(p:usize,n:usize):u64;
function leaf(read x:usize):usize{return x+1;}
trusted function main():void {
 let rounds=be_rounds();let xs:[usize;1024]=[0;1024];let r:usize=0;
 let begin=be_now();
 while(r<rounds){let i:usize=0;while(i<1024){
 let a=xs[i];MIDDLE let b=xs[i];xs[i]=(a+b)/2+1+t-t;i=i+1;
 }r=r+1;}
 let elapsed=be_now()-begin;
 let sum:u64=0;let j:usize=0;while(j<1024){sum=sum+be_audit(xs[j],j);j=j+1;}
 print("ns=");print(elapsed);print(" checksum=");println(sum);
}
'''.replace('MIDDLE',middle)

def execute(out,key,entry,rounds,tag,timing=False,mutate=False):
    env={**os.environ,'BE_ROUNDS':str(rounds),'BE_TIMING':str(int(timing)),'BE_MUTATE':str(int(mutate))}
    text=command([entry['exe']],out/(tag+'.log'),env,73 if mutate else 0)
    if mutate:return None
    match=re.fullmatch(r'ns=(\d+) checksum=(\d+)\s*',text);assert match,text
    ns,checksum=map(int,match.groups());assert checksum==1024*rounds and (ns>0)==timing
    return {'key':key,'rounds':rounds,'ns':ns,'checksum':checksum}

def build(out):
    out.mkdir(parents=True,exist_ok=False)
    compilers={'old':ROOT/'reports/owner-i4/tn-final.exe','new':ROOT/'reports/bounds-effects/tn-final.exe'}
    assert all(sha(v)==PINS[k] for k,v in compilers.items())
    inputs=[Path(__file__).resolve(),HERE/'support.c',*compilers.values()]
    m={'hashes':{str(p):sha(p) for p in inputs},'bins':{},'checks':[],'negative':0,'code':[]}
    obj=out/'support.o';command(['clang','-O2','-Wall','-Wextra','-Werror','-D_CRT_SECURE_NO_WARNINGS','-c',HERE/'support.c','-o',obj],out/'support-build.log');m['hashes'][str(obj)]=sha(obj)
    for case in ('adjacent','scalar_calls','opaque'):
        src=out/(case+'.tn');src.write_text(source(case),encoding='utf-8');m['hashes'][str(src)]=sha(src)
        for opt in ('O0','O2'):
            for mem in ('gc','no_gc'):
                for arm,tn in compilers.items():
                    key=f'{case}-{opt}-{mem}-{arm}';exe=out/(key+'.exe');ir=out/(key+'.ll')
                    env={**os.environ,'TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_INCR_DIR':str(out/('cache-'+arm)),'TN_RUNTIME_CACHE_DIR':str(out/('rt-'+mem))}
                    cmd=[tn,'build','-'+opt,'--emit-llvm','--emit-mir',src,'--link',obj,'-o',exe]
                    if mem=='no_gc':cmd+=['--no-gc']
                    text=command(cmd,out/(key+'-build.log'),env);text=text[text.index("; ModuleID = 'typednative'"):];ir.write_text(text,encoding='utf-8')
                    count=text.count('call void @tn_bounds_check(');assert count==(4 if arm=='old' or case=='opaque' else 3),(key,count)
                    m['bins'][key]={'exe':str(exe),'case':case,'opt':opt,'mem':mem,'arm':arm,'guards':count}
                    for p in (exe,ir):m['hashes'][str(p)]=sha(p)
                    for rounds in (1,17,128):m['checks'].append(execute(out,key,m['bins'][key],rounds,f'verify-{key}-r{rounds}'))
                    execute(out,key,m['bins'][key],17,f'negative-{key}',mutate=True);m['negative']+=1
                old=out/f'{case}-{opt}-{mem}-old.exe';new=out/f'{case}-{opt}-{mem}-new.exe'
                m['code'].append({'case':case,'opt':opt,'mem':mem,'text_identical':text_bytes(old)==text_bytes(new)})
                print(m['code'][-1],flush=True)
    assert all(sha(p)==h for p,h in m['hashes'].items())
    (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8')

def measure(out):
    m=json.loads((out/'manifest.json').read_text());assert all(sha(p)==h for p,h in m['hashes'].items())
    for gate in ('nextest','corpus','ledger'):assert (ROOT/f'reports/bounds-effects/{gate}.exit').read_text().strip()=='0',gate
    assert not (out/'samples.json').exists();rows=[];summary=[]
    for case in ('adjacent','scalar_calls','opaque'):
        for opt in ('O0','O2'):
            for mem in ('gc','no_gc'):
                groups={'old':[],'new':[]};ratios=[]
                for block in range(8):
                    per={'old':[],'new':[]}
                    for pos,arm in enumerate(('old','new','new','old') if block%2==0 else ('new','old','old','new')):
                        key=f'{case}-{opt}-{mem}-{arm}';r=execute(out,key,m['bins'][key],128,f'time-{key}-b{block}-p{pos}',timing=True)
                        rows.append({'case':case,'opt':opt,'mem':mem,'arm':arm,'block':block,'position':pos,**r});groups[arm].append(r['ns']);per[arm].append(r['ns'])
                    ratios.append(statistics.median(per['old'])/statistics.median(per['new']))
                old,new=map(statistics.median,(groups['old'],groups['new']));s={'case':case,'opt':opt,'mem':mem,'old_ns':old,'new_ns':new,'ratio':old/new,'block_min':min(ratios),'block_max':max(ratios),'favorable':sum(r>1 for r in ratios)};summary.append(s);print(s,flush=True)
    assert len(rows)==384 and all(sha(p)==h for p,h in m['hashes'].items())
    (out/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');(out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('stage',choices=['build','measure']);p.add_argument('--out',type=Path,required=True);a=p.parse_args();{'build':build,'measure':measure}[a.stage](a.out.resolve())
