"""Recheck the exact selected revision against its storage-disabled baseline."""
import argparse
import json
import os
from pathlib import Path
import statistics
import struct

from prepare import PREFIX
from run import ROOT, HERE, command, oracle, sha

MAIN='''extern(native) function or_init():void;
extern(native) function or_validate():u64;
extern(native) function it_seed(frame:u64):f32;
extern(native) function it_consume(a:f32,b:f32,c:f32,d:f32,frame:u64):u64;
function native_factory(x:f32):vec<f32,4>{let value=vec4(x,x+1.0,x+2.0,x+3.0);return value;}
trusted function main():void{
 or_init();let policy=or_case();if(or_validate()!=0 && policy!=3){independent();}
 let n=u(or_n());let rounds=or_rounds();let frame:u64=0;let sum:u64=0;
 let c=mem.alloc_count();let f=mem.free_count();let start=or_now();
 if(policy==3){while(frame<rounds){let v=native_factory(it_seed(frame));sum=sum+it_consume(v.x,v.y,v.z,v.w,frame);frame=frame+1;}}
 else if(policy==2){{let out=Owner(array.Array<Row>.with_capacity(n),0,0);while(frame<rounds){fill(write out,n,frame);sum=sum+audit(out,n,frame);frame=frame+1;}}}
 else{while(frame<rounds){{let out:Owner;if(policy==0){out=factory(n,frame);}else{out=Owner(array.Array<Row>.with_capacity(n),0,0);fill(write out,n,frame);}sum=sum+audit(out,n,frame);}frame=frame+1;}}
 let elapsed=or_now()-start;let allocs=mem.alloc_count()-c;let frees=mem.free_count()-f;
 print("ns=");print(elapsed);print(" checksum=");print(sum);print(" allocs=");print(allocs);print(" frees=");println(frees);
}
'''
C_EXTRA='''
#include <string.h>
float it_seed(uint64_t frame){return (float)(frame%251);}
uint64_t it_consume(float a,float b,float c,float d,uint64_t frame){
 float x=(float)(frame%251);
 if(verify && setting("OR_MUTATE",0)){float t=a;a=b;b=t;}
 if(verify && (a!=x||b!=x+1||c!=x+2||d!=x+3)){fputs("native field mismatch\\n",stderr);exit(73);}
 uint32_t bits[4];memcpy(bits,&a,4);memcpy(bits+1,&b,4);memcpy(bits+2,&c,4);memcpy(bits+3,&d,4);
 return (uint64_t)bits[0]+bits[1]+bits[2]+bits[3];
}
'''


def expected(n,r,p):
    if p!=3:return oracle(n,r,p)
    values=[sum(struct.unpack('<I',struct.pack('<f',i+j))[0] for j in range(4)) for i in range(251)]
    return r//251*sum(values)+sum(values[:r%251])


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--baseline',type=Path,required=True);parser.add_argument('--candidate',type=Path,required=True)
    parser.add_argument('--out',type=Path,required=True);parser.add_argument('--stage',choices=('build','measure'),required=True)
    args=parser.parse_args();out=args.out.resolve()
    def execute(info,n,r,p,label,timed=False,mutate=False):
        env={**os.environ,'OR_N':str(n),'OR_ROUNDS':str(r),'OR_CASE':str(p),'OR_VERIFY':str(int(not timed)),
             'OR_TIMING':str(int(timed)),'OR_MUTATE':str(int(mutate))}
        log=out/(label+'.log');assert not log.exists()
        text=command([info['exe']],log,env,73 if mutate else 0)
        if mutate:assert 'field mismatch' in text;return None
        line=[s for s in text.splitlines() if s.startswith('ns=')];assert len(line)==1,text
        row=dict((k,int(v)) for k,v in (t.split('=') for t in line[0].split()))
        assert set(row)=={'ns','checksum','allocs','frees'} and row['checksum']==expected(n,r,p)
        assert (row['ns']>0)==timed
        if timed:assert row['allocs']==row['frees']==0
        return row
    if args.stage=='build':
        out.mkdir();src=out/'source';src.mkdir();bins={};hashes={}
        def track(p):hashes[str(p)]=sha(p)
        c=src/'support.c';c.write_text((HERE/'support.c').read_text(encoding='utf-8')+C_EXTRA,encoding='utf-8')
        obj=out/'support.o';command(['clang','-O2','-Wall','-Wextra','-Werror','-D_CRT_SECURE_NO_WARNINGS','-c',c,'-o',obj],out/'helper-build.log');track(c);track(obj)
        for counted in (False,True):
            text=PREFIX+MAIN
            if not counted:text='function no_count():u64{return 0;}\n'+text.replace('import core.mem;\n','').replace('mem.alloc_count()','no_count()').replace('mem.free_count()','no_count()')
            f=src/('counted.tn' if counted else 'stock.tn');f.write_text(text,encoding='utf-8');track(f)
        checks=[]
        for label,compiler in [('baseline',args.baseline.resolve()),('candidate',args.candidate.resolve())]:
            track(compiler)
            for mode in ('gc','no_gc'):
                for kind in ('stock','counted'):
                    key=f'{label}-{mode}-{kind}';exe=out/(key+'.exe')
                    env={**os.environ,'TN_INCR_DIR':str(out/(key+'-cache')),'TN_RUNTIME_CACHE_DIR':str(out/(mode+'-'+kind+'-rt'))}
                    cmd=[compiler,'build','--backend','llvm','-O2','--emit-llvm',src/(kind+'.tn'),'--link',obj,'-o',exe]
                    if mode=='no_gc':cmd.append('--no-gc')
                    text=command(cmd,out/(key+'-build.log'),env);ll=out/(key+'.ll');ll.write_text(text,encoding='utf-8')
                    if kind=='stock':assert '@tn_alloc_count(' not in text and '@tn_free_count(' not in text
                    bins[key]={'exe':str(exe),'label':label,'mode':mode,'kind':kind};track(exe);track(ll)
                    for p in range(4):
                        for n in ((0,) if p==3 else (0,1,17,4096)):
                            row=execute(bins[key],n,3,p,f'verify-{key}-p{p}-n{n}')
                            wanted=0
                            if kind=='counted':wanted=(3 if label=='baseline' else 0) if p==3 else (3*(2 if label=='baseline' else 1) if p==0 else 3 if p==1 else 1)
                            assert row['allocs']==wanted,(key,p,n,row,wanted)
                            assert row['frees']==(wanted if mode=='no_gc' else 0),(key,p,row)
                            checks.append({'key':key,'policy':p,'n':n,**row})
                    if kind=='stock':
                        for p in (0,3):execute(bins[key],17,2,p,f'negative-{key}-p{p}',mutate=True)
        track(Path(__file__).resolve());m={'bins':bins,'hashes':hashes,'checks':checks,'negatives':8}
        (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8');print('Build/verify passed:',len(checks),'positive,8 negative.')
        return
    m=json.loads((out/'manifest.json').read_text(encoding='utf-8'));assert all(sha(p)==h for p,h in m['hashes'].items())
    rows=[];summary=[]
    for mode in ('gc','no_gc'):
        for p,n in [(0,1),(0,17),(0,4096),(1,17),(2,17),(3,0)]:
            r=256
            for attempt in range(3):
                samples=[execute(m['bins'][f'{label}-{mode}-stock'],n,r,p,f'pilot-{mode}-p{p}-n{n}-a{attempt}-{label}',True)['ns'] for label in ('baseline','candidate')]
                if min(samples)>=5000000:break
                r=min(2000000,max(r+1,int(r*10000000/min(samples))))
            group=[]
            for block in range(8):
                for slot,arm in enumerate('ABBA' if block%2==0 else 'BAAB'):
                    label='baseline' if arm=='A' else 'candidate';row=execute(m['bins'][f'{label}-{mode}-stock'],n,r,p,f'stock-{mode}-p{p}-n{n}-b{block}-s{slot}',True)
                    item={'mode':mode,'policy':p,'n':n,'rounds':r,'block':block,'slot':slot,'arm':arm,**row};rows.append(item);group.append(item)
            a,b=[statistics.median(x['ns'] for x in group if x['arm']==arm) for arm in 'AB']
            summary.append({'mode':mode,'policy':p,'n':n,'rounds':r,'baseline_ns':a,'candidate_ns':b,'ratio':a/b})
            print(summary[-1],flush=True)
    assert all(sha(p)==h for p,h in m['hashes'].items())
    (out/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');(out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')


if __name__=='__main__':main()
