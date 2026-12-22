"""Final default/opt-in native output parity against the measured compiler pair."""
import json,os
from pathlib import Path
import run as b
HERE=Path(__file__).resolve().parent
OUT=HERE/'target/delivery-parity2'
if __name__=='__main__':
    OUT.mkdir(parents=True,exist_ok=False)
    base=HERE/'target/final2';m=json.loads((base/'manifest.json').read_text())
    assert all(b.sha(p)==h for p,h in m['hashes'].items())
    tn=b.ROOT/'reports/bounds-effects/tn-delivery-final.exe'
    assert b.sha(tn)=='dcc3ea1cf1b1f170c6a500ba7fad36b609eac21a145fbab0e76becdfb2191b5c'
    hashes={str(tn):b.sha(tn),str(Path(__file__).resolve()):b.sha(Path(__file__).resolve()),str(base/'manifest.json'):b.sha(base/'manifest.json')};rows=[]
    for case in ('adjacent','scalar_calls','opaque'):
        for opt in ('O0','O2'):
            for mem in ('gc','no_gc'):
                for mode in ('0','1'):
                    key=f'{case}-{opt}-{mem}-m{mode}';exe=OUT/(key+'.exe');src=base/(case+'.tn')
                    env={**os.environ,'TN_EXPERIMENTAL_BOUNDS_CHECKS':mode,'TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_INCR_DIR':str(OUT/'cache'),'TN_RUNTIME_CACHE_DIR':str(OUT/('rt-'+mem))}
                    cmd=[tn,'build','-'+opt,'--emit-llvm','--emit-mir',src,'--link',base/'support.o','-o',exe]
                    if mem=='no_gc':cmd+=['--no-gc']
                    text=b.command(cmd,OUT/(key+'-build.log'),env)
                    count=text.count('call void @tn_bounds_check(');assert count==(4 if mode=='0' or case=='opaque' else 3)
                    ref=m['bins'][f"{case}-{opt}-{mem}-{'old' if mode=='0' else 'new'}"]
                    native_equal=b.text_bytes(exe)==b.text_bytes(Path(ref['exe']))
                    emitted=text[text.index("; ModuleID = 'typednative'"):]
                    reference=Path(ref['exe']).with_suffix('.ll').read_text(encoding='utf-8')
                    assert emitted==reference,key
                    entry={'exe':str(exe)};r=b.execute(OUT,key,entry,128,'verify-'+key)
                    rows.append({'case':case,'opt':opt,'mem':mem,'mode':mode,'reference':ref['exe'],'llvm_identical':True,'text_identical':native_equal,**r})
                    hashes[str(exe)]=b.sha(exe)
    assert all(b.sha(p)==h for p,h in hashes.items())
    (OUT/'parity.json').write_text(json.dumps({'hashes':hashes,'rows':rows},indent=2),encoding='utf-8');print('All24 final emitted LLVM modules match measured-reference IR;24 complete native field audits pass. Linked text equality is recorded, not assumed.')
