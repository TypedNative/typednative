"""Same-compiler opt-in owner destination experiment; counters are never timed."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import statistics
import struct

HERE=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('owner_slot_bench',HERE.parent/'owner_copies/run.py')
b=importlib.util.module_from_spec(spec);spec.loader.exec_module(b)
SIZES=(48,128,512,4096,16384)

def text_section(path):
    raw=path.read_bytes()
    if raw[:2]!=b'MZ':return None
    pe=struct.unpack_from('<I',raw,0x3c)[0]
    count=struct.unpack_from('<H',raw,pe+6)[0]
    first=pe+24+struct.unpack_from('<H',raw,pe+20)[0]
    for i in range(count):
        row=first+i*40
        if raw[row:row+5]==b'.text':
            size,start=struct.unpack_from('<II',raw,row+16)
            return raw[start:start+size]
    raise AssertionError('no native text')

def build(out,compiler):
    out.mkdir(parents=True,exist_ok=False)
    inputs=[Path(__file__).resolve(),HERE.parent/'owner_copies/run.py',HERE.parent/'owner_copies/support.c',HERE.parent/'owner_isolation/support.c',HERE.parent/'owner_isolation/run.py',HERE.parent/'owner_isolation/prepare.py',compiler]
    m={'compiler':str(compiler),'hashes':{str(p):b.sha(p) for p in inputs},'bins':{},'checks':[],'negatives':0}
    support=out/'support.c';support.write_bytes((inputs[3].read_text(encoding='utf-8')+'\n'+inputs[2].read_text(encoding='utf-8')).encode())
    obj=out/'support.o';b.command(['clang','-O2','-Wall','-Wextra','-Werror','-D_CRT_SECURE_NO_WARNINGS','-c',support,'-o',obj],out/'support-build.log')
    for p in [support,obj]:m['hashes'][str(p)]=b.sha(p)
    for size in SIZES:
        for mem in ['gc','no_gc']:
            for kind in ['stock','counted']:
                src=out/f's{size}_{mem}_{kind}.tn';src.write_bytes(b.source(size,kind=='counted').encode())
                m['hashes'][str(src)]=b.sha(src)
                for mode in [0,1]:
                    key=f's{size}-{mem}-{kind}-m{mode}';exe=out/(key+'.exe');ir=out/(key+'.ll')
                    env={**os.environ,'TN_EXPERIMENTAL_OWNER_SLOTS':str(mode),'TN_INCR_DIR':str(out/'cache'),'TN_RUNTIME_CACHE_DIR':str(out/f'rt-{mem}-{kind}')}
                    cmd=[compiler,'build','-O2','--emit-llvm','--emit-mir',src,'--link',obj,'-o',exe]
                    if mem=='no_gc':cmd+=['--no-gc']
                    emitted=b.command(cmd,out/(key+'-build.log'),env);emitted=emitted[emitted.index("; ModuleID = 'typednative'"):];ir.write_bytes(emitted.encode())
                    assert ('call void @tn_i4_slot_v1_' in emitted)==(mode==1 and size>48),key
                    if kind=='stock':assert '@tn_alloc_count(' not in emitted and '@tn_free_count(' not in emitted
                    entry={'exe':str(exe),'size':size,'mode':mem,'kind':kind,'abi':mode,'ir':str(ir)};m['bins'][key]=entry
                    for p in [exe,ir]:m['hashes'][str(p)]=b.sha(p)
                    for n in [0,1,17]:
                        for policy in [0,1]:
                            row=b.execute(out,entry,n,3,policy,f'verify-{key}-n{n}-p{policy}')
                            if kind=='counted':
                                assert row['allocs']==3,row
                                assert row['frees']==(row['allocs'] if mem=='no_gc' else 0),row
                            m['checks'].append({'key':key,'n':n,'policy':policy,**row})
                    b.execute(out,entry,17,3,0,f'negative-{key}',mutate=True);m['negatives']+=1
                a=out/f's{size}-{mem}-{kind}-m0.exe';c=out/f's{size}-{mem}-{kind}-m1.exe'
                if size==48 and text_section(a) is not None:assert text_section(a)==text_section(c),'no-POD native control differs'
                print('Built and verified',size,mem,kind,flush=True)
    assert all(b.sha(p)==h for p,h in m['hashes'].items())
    (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8')

def measure(out):
    gates=HERE.parents[2]/'reports/owner-i4'
    for gate in ['nextest','corpus-mode1','ledger','ledger-mode1']:
        assert (gates/(gate+'.exit')).read_text().strip()=='0',gate
    m=json.loads((out/'manifest.json').read_text());assert all(b.sha(p)==h for p,h in m['hashes'].items())
    assert not (out/'samples.json').exists()
    rows=[];summary=[]
    for size in SIZES:
        for mem in ['gc','no_gc']:
            for n in [1,17]:
                for policy in [0,1]:
                    groups=[[],[]];ratios=[]
                    for block in range(8):
                        per=[[],[]];order=[0,1,1,0] if block%2==0 else [1,0,0,1]
                        for pos,mode in enumerate(order):
                            key=f's{size}-{mem}-stock-m{mode}';entry=m['bins'][key]
                            r=b.execute(out,entry,n,12000,policy,f'time-s{size}-{mem}-n{n}-p{policy}-b{block}-{pos}',timed=True)
                            rows.append({'size':size,'mem':mem,'n':n,'policy':policy,'block':block,'position':pos,'abi':mode,**r})
                            per[mode].append(r['ns']);groups[mode].append(r['ns'])
                        ratios.append(statistics.median(per[0])/statistics.median(per[1]))
                    old,new=map(statistics.median,groups)
                    result={'size':size,'mem':mem,'n':n,'policy':policy,'old_ns':old,'new_ns':new,'ratio':old/new,'block_min':min(ratios),'block_max':max(ratios),'favorable':sum(r>1 for r in ratios)}
                    summary.append(result);print(result,flush=True)
    assert len(rows)==1280 and all(b.sha(p)==h for p,h in m['hashes'].items())
    (out/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8');(out/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('stage',choices=['build','measure']);p.add_argument('--out',type=Path,required=True);p.add_argument('--compiler',type=Path,default=HERE.parents[2]/'reports/owner-i4/tn-final.exe');a=p.parse_args()
    if a.stage=='build':build(a.out.resolve(),a.compiler.resolve())
    else:measure(a.out.resolve())
