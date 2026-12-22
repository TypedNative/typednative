"""Fresh-slot IR diagnostic only; not a general compiler transformation."""
import argparse
import importlib.util
import json
from pathlib import Path
import re
import statistics

HERE=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('owner_copy_bench',HERE/'run.py')
bench=importlib.util.module_from_spec(spec);spec.loader.exec_module(bench)
SIZES=(48,4096,16384)


def transform(raw):
    symbol=re.search(r'!DISubprogram\(name: "factory", linkageName: "([^"]+)"',raw)[1]
    match=re.search(rf'^define dso_local (%\w+) @{symbol}\([^\n]*\)[^\n]*\{{\n.*?^\}}',raw,re.M|re.S)
    assert match
    ty=match[1];body=match[0]
    returned=re.findall(rf'^  ret {ty} (%\w+)([^\n]*)$',body,re.M);assert len(returned)==1
    value,md=returned[0]
    slot=re.search(rf'^  {value} = load {ty}, ptr (%\w+),',body,re.M)[1]
    assert body.count(f'{slot} = alloca {ty},')==1
    # Only this known fresh returned record is redirected. No payload, flag,
    # cleanup, initializer or source-level ordering is otherwise changed.
    body=body.replace(f'define dso_local {ty} @{symbol}(',f'define dso_local void @{symbol}(ptr noalias sret({ty}) %owner_result, ',1)
    body,count=re.subn(rf'^  {slot} = alloca {ty}, align \d+([^\n]*)$',rf'  {slot} = getelementptr {ty}, ptr %owner_result, i32 0\1',body,flags=re.M);assert count==1
    body=body.replace(f'  ret {ty} {value}{md}',f'  ret void{md}')
    raw=raw[:match.start()]+body+raw[match.end():]
    pattern=rf'^  (%\w+) = call {ty} @{symbol}\(([^\n]*)\)([^\n]*)\n  store {ty} \1, ptr (%\w+), align \d+[^\n]*$'
    seen=[]
    def call(m):
        seen.append(m[4]);return f'  call void @{symbol}(ptr sret({ty}) {m[4]}, {m[2]}){m[3]}'
    raw,count=re.subn(pattern,call,raw,flags=re.M)
    assert count==3 and raw.count('@'+symbol+'(')==4,(symbol,count)
    assert f'call {ty} @{symbol}' not in raw
    return raw,{'symbol':symbol,'type':ty,'returned_local':slot,'fresh_call_sites':count,'destinations':seen}


def build(args):
    base=args.out.resolve();original=json.loads((base/'manifest.json').read_text())
    assert all(bench.sha(p)==h for p,h in original['hashes'].items())
    out=base/'sret';out.mkdir(exist_ok=False)
    m={'bins':{},'hashes':dict(original['hashes']),'checks':[],'transforms':{},'scope':'Diagnostic only: three fresh direct call result slots in the generated fixture.'}
    m['hashes'][str(Path(__file__).resolve())]=bench.sha(Path(__file__).resolve())
    for key,entry in original['bins'].items():
        if entry['size'] not in SIZES:continue
        runtime,=(base/(entry['mode']+'-'+entry['kind']+'-rt')).glob('*.o')
        helper=base/'support.o'
        raw,proof=transform(Path(entry['ir']).read_text(encoding='utf-8'))
        ll=out/(key+'.ll');ll.write_bytes(raw.encode());exe=out/(key+'.exe')
        bench.command(['clang',ll,runtime,*bench.FLAGS,helper,'-o',exe],out/(key+'-build.log'))
        new={**entry,'ir':str(ll),'exe':str(exe)};m['bins'][key]=new;m['transforms'][key]=proof
        for p in (runtime,helper,ll,exe):m['hashes'][str(p)]=bench.sha(p)
        for policy in range(3):
            for n in (0,1,17):
                row=bench.execute(out,new,n,3,policy,f'verify-{key}-p{policy}-n{n}')
                if entry['kind']=='counted':
                    assert row['allocs']==3 and row['frees']==(3 if entry['mode']=='no_gc' else 0),row
                m['checks'].append({'key':key,'policy':policy,'n':n,**row})
            if entry['kind']=='stock':bench.execute(out,new,17,3,policy,f'negative-{key}-p{policy}',mutate=True)
        if entry['kind']=='stock':
            for flag,suffix in [('-emit-llvm','optimized.ll'),('', 's')]:
                cmd=['clang',ll,*bench.FLAGS,'-S']+([flag] if flag else [])+['-o',out/(key+'.'+suffix)]
                bench.command(cmd,out/(key+'-'+suffix+'.log'))
        print('Verified fresh-slot diagnostic',key,flush=True)
    (out/'manifest.json').write_text(json.dumps(m,indent=2))


def measure(args):
    base=args.out.resolve();out=base/'sret';a=json.loads((base/'manifest.json').read_text());b=json.loads((out/'manifest.json').read_text())
    assert all(bench.sha(p)==h for p,h in b['hashes'].items())
    samples=[];summary=[]
    for size in SIZES:
        for mode in ('gc','no_gc'):
            key=f's{size}-{mode}-stock';entries={'A':a['bins'][key],'B':b['bins'][key]};rounds=256
            for attempt in range(4):
                ns=[bench.execute(out,e,1,rounds,0,f'pilot-{key}-a{attempt}-{arm}',True)['ns'] for arm,e in entries.items()]
                if min(ns)>=5000000:break
                rounds=min(2000000,max(rounds+1,int(rounds*10000000/min(ns))))
            group=[]
            for block in range(8):
                for slot,arm in enumerate('ABBA' if block%2==0 else 'BAAB'):
                    row=bench.execute(out,entries[arm],1,rounds,0,f'stock-{key}-b{block}-s{slot}',True)
                    item={'size':size,'mode':mode,'rounds':rounds,'block':block,'slot':slot,'arm':arm,**row};samples.append(item);group.append(item)
            med={arm:statistics.median(r['ns'] for r in group if r['arm']==arm)/rounds for arm in entries}
            ratios=[statistics.median(r['ns'] for r in group if r['block']==block and r['arm']=='A')/statistics.median(r['ns'] for r in group if r['block']==block and r['arm']=='B') for block in range(8)]
            row={'size':size,'mode':mode,'ns_per_frame':med,'ratio':med['A']/med['B'],'block_range':[min(ratios),max(ratios)],'favorable_blocks':sum(r>1 for r in ratios)};summary.append(row);print(row,flush=True)
    assert all(bench.sha(p)==h for p,h in b['hashes'].items())
    (out/'samples.json').write_text(json.dumps(samples,indent=2));(out/'summary.json').write_text(json.dumps(summary,indent=2))


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('stage',choices=('build','measure'));parser.add_argument('--out',type=Path,default=HERE/'target/final1');args=parser.parse_args()
    if args.stage=='build':build(args)
    else:measure(args)
