"""Source-only destination-writing experiment, after the main timing suite."""
import argparse
import hashlib
import json
from pathlib import Path
import random
from run import HERE,ROOT,command,execute,summarize,sources


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tn',type=Path,default=ROOT/'reports/native-data/tn.exe')
    parser.add_argument('--repeat',type=int,default=21)
    args=parser.parse_args();args.tn=args.tn.resolve()
    out=HERE/'target/returns';out.mkdir(parents=True,exist_ok=True)
    base=HERE/'target/final';m=json.loads((base/'manifest.json').read_text())
    assert m['sources']==sources() and m['compiler']==hashlib.sha256(args.tn.read_bytes()).hexdigest()
    assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in m['hashes'].items())
    original=(HERE/'bench.tn').read_text()
    old='dst[i]=factory(xs[i],ys[i]);'
    assert original.count(old)==1
    edited=original.replace(old,'factory_into(write dst[i],xs[i],ys[i]);')
    edited+='\nfunction factory_into(write out:vec<f32,4>,a:vec<f32,4>,b:vec<f32,4>):void{out=a*0.5+b;}\n'
    counted=out/'destination_counted.tn';counted.write_text(edited,encoding='utf-8')
    stock=out/'destination_stock.tn';stock.write_text('function stock_count():u64{return 0;}\n'+edited.replace('mem.alloc_count()','stock_count()').replace('mem.free_count()','stock_count()'),encoding='utf-8')
    bins={};diagnostic={}
    for profile in ['generic','native']:
        bins[profile]={};diagnostic[profile]={}
        for language in ['tn_gc','tn_no_gc']:
            for enable_count,source in [(False,stock),(True,counted)]:
                key=f'{profile}_{language}'+('_counted' if enable_count else '')
                exe=out/f'{key}.exe'
                cmd=[args.tn,'build','--backend','llvm','-O2',source,'--link',base/'support.obj','-o',exe]
                if language=='tn_no_gc':cmd+=['--no-gc']
                if profile=='native':cmd+=['--target-cpu','native']
                command(cmd,out/f'{key}-build.log')
                (diagnostic if enable_count else bins)[profile][language]=str(exe)
    checks=[]
    for profile in bins:
        for language in bins[profile]:
            for n in [0,1,3,4,7,8,9,17,257]:
                for counted_flag,exe in [(False,bins[profile][language]),(True,diagnostic[profile][language])]:
                    value=execute(exe,10,n,3);assert value['allocs']==value['frees']==0
                    checks.append({'profile':profile,'language':language,'counted':counted_flag,'n':n,**value})
    (out/'verification.json').write_text(json.dumps(checks,indent=2))
    files=[counted,stock,Path(__file__),*[Path(p) for table in [*bins.values(),*diagnostic.values()] for p in table.values()]]
    hashes={str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in files}
    (out/'manifest.json').write_text(json.dumps({'sources':sources(),'hashes':hashes,'base_manifest':hashlib.sha256((base/'manifest.json').read_bytes()).hexdigest()},indent=2))
    data={'method':{'repeat':args.repeat,'warmups':2,'note':'Same body and fields; factory result versus write destination versus inline; no compiler changes, builds complete before timing.'},'checks':checks,'cases':{}}
    rng=random.Random(20261126)
    for profile in bins:
        for size,n,rounds in [('cache',256,64),('stream',65536,4)]:
            configs={f'{language}_{shape}':(m['bins'][profile+'_O2'][language] if shape!='destination' else bins[profile][language],11 if shape=='inline' else 10)
                     for language in bins[profile] for shape in ['factory','destination','inline']}
            rows={key:[] for key in configs}
            for i in range(args.repeat+2):
                order=list(configs);rng.shuffle(order)
                for key in order:
                    exe,kind=configs[key];value=execute(exe,kind,n,rounds)
                    if i>=2:rows[key].append(value)
            key=f'{profile}_{size}';data['cases'][key]={'n':n,'rounds':rounds,'samples':rows,'summary':{k:summarize(v) for k,v in rows.items()}}
            (out/'results.json').write_text(json.dumps(data,indent=2))
            print(key,{k:round(summarize(v)['median_ms'],4) for k,v in rows.items()},flush=True)
    assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in hashes.items())
    print('DONE: destination experiment;',sum(len(v) for row in data['cases'].values() for v in row['samples'].values()),'stock samples;',len(checks),'boundary/count checks; zero destination allocations',flush=True)


if __name__=='__main__':main()
