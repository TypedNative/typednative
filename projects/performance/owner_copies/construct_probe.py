"""Coalesce only the fixture's unexposed numeric array into its fresh result field."""
import argparse
import importlib.util
import json
from pathlib import Path
import re
import shutil
from types import SimpleNamespace

HERE=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('owner_copy_sret',HERE/'sret_probe.py')
probe=importlib.util.module_from_spec(spec);spec.loader.exec_module(probe)
bench=probe.bench
SIZES=(4096,16384)


def transform(raw, size):
    raw, proof=probe.transform(raw)
    symbol=proof['symbol'];ty=proof['type'];padding=(size-48)//8
    # These generated fixtures have exactly rows, tag, numeric padding. No
    # address of the factory's padding is observable, and the output is fresh.
    assert re.search(rf'^{ty} = type \{{ %\w+, i64, \[{padding} x i64\] \}}$',raw,re.M)
    match=re.search(rf'^define dso_local void @{symbol}\([^\n]*\)[^\n]*\{{\n.*?^\}}',raw,re.M|re.S)
    assert match
    body=match[0]
    pattern=rf'^  (%\w+) = alloca \[{padding} x i64\], align 8([^\n]*)$'
    locals_=re.findall(pattern,body,re.M);assert len(locals_)==1,locals_
    body,count=re.subn(pattern,rf'  \1 = getelementptr {ty}, ptr %owner_result, i32 0, i32 2\2',body,flags=re.M)
    assert count==1
    proof['numeric_field_slot']=locals_[0][0];proof['field_index']=2
    return raw[:match.start()]+body+raw[match.end():],proof


def build(args):
    base=args.out.resolve();original=json.loads((base/'manifest.json').read_text())
    assert all(bench.sha(p)==h for p,h in original['hashes'].items())
    root=base/'construct';root.mkdir(exist_ok=False);shutil.copyfile(base/'manifest.json',root/'manifest.json')
    out=root/'sret';out.mkdir()
    m={'bins':{},'hashes':dict(original['hashes']),'checks':[],'transforms':{},
       'scope':'Diagnostic: explicit fresh return slot plus one unexposed POD array field; no owner-resource coalescing.'}
    for p in (Path(__file__).resolve(),HERE/'sret_probe.py'):m['hashes'][str(p)]=bench.sha(p)
    for key,entry in original['bins'].items():
        if entry['size'] not in SIZES:continue
        runtime,=(base/(entry['mode']+'-'+entry['kind']+'-rt')).glob('*.o');helper=base/'support.o'
        raw,proof=transform(Path(entry['ir']).read_text(encoding='utf-8'),entry['size'])
        ll=out/(key+'.ll');ll.write_bytes(raw.encode());exe=out/(key+'.exe')
        bench.command(['clang',ll,runtime,*bench.FLAGS,helper,'-o',exe],out/(key+'-build.log'))
        new={**entry,'ir':str(ll),'exe':str(exe)};m['bins'][key]=new;m['transforms'][key]=proof
        for p in (runtime,helper,ll,exe):m['hashes'][str(p)]=bench.sha(p)
        for policy in range(3):
            for n in (0,1,17):
                row=bench.execute(out,new,n,3,policy,f'verify-{key}-p{policy}-n{n}')
                if entry['kind']=='counted':assert row['allocs']==3 and row['frees']==(3 if entry['mode']=='no_gc' else 0),row
                m['checks'].append({'key':key,'policy':policy,'n':n,**row})
            if entry['kind']=='stock':bench.execute(out,new,17,3,policy,f'negative-{key}-p{policy}',mutate=True)
        if entry['kind']=='stock':
            for flag,suffix in [('-emit-llvm','optimized.ll'),('','s')]:
                cmd=['clang',ll,*bench.FLAGS,'-S']+([flag] if flag else [])+['-o',out/(key+'.'+suffix)]
                bench.command(cmd,out/(key+'-'+suffix+'.log'))
        print('Verified direct-POD-field diagnostic',key,flush=True)
    (out/'manifest.json').write_text(json.dumps(m,indent=2))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('stage',choices=('build','measure'));parser.add_argument('--out',type=Path,default=HERE/'target/final1');args=parser.parse_args()
    if args.stage=='build':build(args)
    else:
        probe.SIZES=SIZES
        probe.measure(SimpleNamespace(out=args.out.resolve()/'construct'))
