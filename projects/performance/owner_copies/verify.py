"""Recompute all reported medians, balances, field checksums and input hashes."""
import argparse
import hashlib
import importlib.util
import itertools
import json
from pathlib import Path
import shutil
import statistics


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def oracle(n,r,k):
    return ((19+17*n+13*k)*r*(r-1)//2 + r*(7+13*n*(n-1)//2+17*k))


def positive_row(row, entry, n):
    assert row['ns']==0 and row['checksum']==oracle(n,3,(entry['size']-48)//8)
    budget=3 if entry['kind']=='counted' else 0
    assert row['allocs']==budget and row['frees']==(budget if entry['mode']=='no_gc' else 0)


def positive_log(log, row, entry, n):
    positive_row(row,entry,n)
    assert log.with_suffix('.log.exit').read_text().strip()=='0'
    lines=[s for s in log.read_text().splitlines() if s.startswith('ns=')]
    assert len(lines)==1
    actual=dict((k,int(v)) for k,v in (part.split('=') for part in lines[0].split()))
    assert actual=={k:row[k] for k in ('ns','checksum','allocs','frees')}


def prepare_payloads(base):
    spec=importlib.util.spec_from_file_location('owner_copy_bench',Path(__file__).with_name('run.py'))
    bench=importlib.util.module_from_spec(spec);spec.loader.exec_module(bench)
    m=json.loads((base/'manifest.json').read_text())
    assert all(sha(p)==h for p,h in m['hashes'].items())
    out=base/'large_payload';out.mkdir(exist_ok=False);checks=[];negative=0
    for key,e in m['bins'].items():
        if e['size'] not in (48,4096):continue
        for policy in range(3):
            row=bench.execute(out,e,4096,3,policy,f'verify-{key}-p{policy}')
            positive_row(row,e,4096);checks.append({'key':key,'policy':policy,**row})
            if e['kind']=='stock':
                bench.execute(out,e,4096,3,policy,f'negative-{key}-p{policy}',mutate=True);negative+=1
    (out/'verification.json').write_text(json.dumps({'checks':checks,'negative':negative},indent=2))
    for name in ('payload17','payload4096'):
        dest=base/name;dest.mkdir(exist_ok=False);shutil.copyfile(base/'manifest.json',dest/'manifest.json')
    print(f'Prepared payloads: {len(checks)} positive/{negative} negative; shared immutable binaries, separate timing directories.')


def verify(base):
    positive=negative=0
    for directory in (base,base/'noinline',base/'sret',base/'construct/sret'):
        m=json.loads((directory/'manifest.json').read_text())
        assert all(sha(p)==h for p,h in m['hashes'].items()),directory
        positive+=len(m['checks']);negative+=len(list(directory.glob('negative-*.log')))
        assert len(m['checks'])==len(m['bins'])*9
        assert len({(r['key'],r['policy'],r['n']) for r in m['checks']})==len(m['checks'])
        for row in m['checks']:
            positive_log(directory/f"verify-{row['key']}-p{row['policy']}-n{row['n']}.log",row,m['bins'][row['key']],row['n'])
        # A corrupted verification record must be rejected even when its count is unchanged.
        bad={**m['checks'][0],'checksum':m['checks'][0]['checksum']+1}
        try:positive_row(bad,m['bins'][bad['key']],bad['n'])
        except AssertionError:pass
        else:raise AssertionError('Tampered positive verification record accepted.')
        for log in directory.glob('negative-*.log'):
            assert log.with_suffix('.log.exit').read_text().strip()=='73'
            assert 'field mismatch' in log.read_text()
    extra=json.loads((base/'large_payload/verification.json').read_text());positive+=len(extra['checks']);negative+=extra['negative']
    original=json.loads((base/'manifest.json').read_text())
    for row in extra['checks']:
        positive_log(base/'large_payload'/f"verify-{row['key']}-p{row['policy']}.log",row,original['bins'][row['key']],4096)
    assert extra['negative']==len(list((base/'large_payload').glob('negative-*.log')))
    for log in (base/'large_payload').glob('negative-*.log'):
        assert log.with_suffix('.log.exit').read_text().strip()=='73' and 'field mismatch' in log.read_text()
    tables={};total=0
    for name,dir_,paired in [('n1',base,False),('n17',base/'payload17',False),('n4096',base/'payload4096',False),('sret',base/'sret',True),('construct',base/'construct/sret',True)]:
        rows=json.loads((dir_/'samples.json').read_text());summaries=json.loads((dir_/'summary.json').read_text());total+=len(rows);table=[]
        assert len(rows)==len(summaries)*(32 if paired else 36)
        for s in summaries:
            g=[r for r in rows if r['size']==s['size'] and r['mode']==s['mode']]
            assert len(g)==(32 if paired else 36)
            n=1 if paired else s['n']
            for r in g:
                assert r['ns']>0 and r['allocs']==r['frees']==0
                assert r['checksum']==oracle(n,r['rounds'],(r['size']-48)//8)
            if paired:
                for block in range(8):assert ''.join(r['arm'] for r in g if r['block']==block)==('ABBA' if block%2==0 else 'BAAB')
                med={a:statistics.median(r['ns'] for r in g if r['arm']==a)/g[0]['rounds'] for a in 'AB'}
                assert med==s['ns_per_frame'] and med['A']/med['B']==s['ratio']
                ratios=[statistics.median(r['ns'] for r in g if r['block']==b and r['arm']=='A')/statistics.median(r['ns'] for r in g if r['block']==b and r['arm']=='B') for b in range(8)]
                assert [min(ratios),max(ratios)]==s['block_range'] and sum(r>1 for r in ratios)==s['favorable_blocks']
                table.append(s)
            else:
                orders=list(itertools.permutations(range(3)))
                for block in range(12):assert tuple(r['policy'] for r in g if r['block']==block)==orders[block%6]
                med={p:statistics.median(r['ns'] for r in g if r['policy']==p)/g[0]['rounds'] for p in range(3)}
                assert med=={int(k):v for k,v in s['ns_per_frame'].items()}
                detail={}
                for p in (1,2):
                    ratios=[next(r['ns'] for r in g if r['block']==b and r['policy']==0)/next(r['ns'] for r in g if r['block']==b and r['policy']==p) for b in range(12)]
                    detail[str(p)]={'ratio':med[0]/med[p],'range':[min(ratios),max(ratios)],'favorable_blocks':sum(r>1 for r in ratios)}
                assert detail['1']['ratio']==s['factory_inline_ratio'] and detail['2']['ratio']==s['factory_fill_ratio']
                table.append({**s,'blocks':detail})
        tables[name]=table
    assert (positive,negative,total)==(474,102,1184),(positive,negative,total)
    result={'positive':positive,'negative':negative,'stock_samples':total,'tables':tables,'verifier_sha256':sha(Path(__file__).resolve())}
    (base/'verified-results.json').write_text(json.dumps(result,indent=2));print(f'Checked {positive} positive, {negative} negative and {total} stock samples; all hashes, oracles, balances and medians agree.')
    return result


def verify_report(path, data):
    text=path.read_text(encoding='utf-8');count=0
    sections=[('Payload1:\n','Payload17:\n','n1',False),
              ('Payload17:\n','Payload4096 control:\n','n17',False),
              ('Payload4096 control:\n','## IR ablation1','n4096',False),
              ('## IR ablation1','## IR ablation2','sret',True),
              ('## IR ablation2','## Validation','construct',True)]
    for start,end,key,paired in sections:
        part=text.split(start,1)[1].split(end,1)[0]
        rows=[line for line in part.splitlines() if line.startswith('| ') and line.split('|')[1].strip().isdigit()]
        expected={(r['size'],r['mode']):r for r in data['tables'][key]};seen=set()
        assert len(rows)==len(expected),(key,len(rows),len(expected))
        for line in rows:
            cells=[c.strip() for c in line.split('|')[1:-1]];ident=(int(cells[0]),cells[1]);assert ident not in seen;seen.add(ident);r=expected[ident]
            if paired:
                values=[f"{r['ns_per_frame'][a]:.2f}" for a in 'AB']+[f"{r['ratio']:.3f}",f"{r['block_range'][0]:.3f}–{r['block_range'][1]:.3f}",f"{r['favorable_blocks']}/8"]
            else:values=[f"{r['ns_per_frame'][str(p)]:.2f}" for p in range(3)]+[f"{r['factory_inline_ratio']:.3f}",f"{r['factory_fill_ratio']:.3f}"]
            assert cells[2:]==values,(key,ident,cells,values);count+=1
    assert count==34
    print('Report tables:',count,'rows agree with verified measurements; no missing/duplicate rows.')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,default=Path(__file__).resolve().parent/'target/final1')
    parser.add_argument('--prepare-payloads',action='store_true')
    parser.add_argument('--report',type=Path)
    args=parser.parse_args()
    if args.prepare_payloads:prepare_payloads(args.out.resolve())
    else:
        result=verify(args.out.resolve())
        if args.report:verify_report(args.report.resolve(),result)
