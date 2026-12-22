"""Recompute every stock summary and validate immutable experiment artifacts."""
import json
from pathlib import Path
import statistics

from run import HERE, REPORT, NAMES, balanced, load, oracle, sha


def batch_report(name):
    out=HERE/'target'/name;m=load(out)
    rows=[json.loads(s) for s in (out/'samples.jsonl').read_text(encoding='utf-8').splitlines()]
    saved=json.loads((out/'summary.json').read_text(encoding='utf-8'))
    assert len(rows)==1152 and len(saved)==36
    groups=[]
    for s in saved:
        subset=[x for x in rows if all(x[k]==s[k] for k in ('mode','policy','n'))]
        assert len(subset)==32 and {x['rounds'] for x in subset}=={s['rounds']}
        blockratios=[]
        for block in range(8):
            group=[x for x in subset if x['block']==block]
            assert [x['name'] for x in group]==balanced(block)
            values={x['name']:x['ns'] for x in group}
            blockratios.append(values['drop']/values['both'])
        for x in subset:
            assert x['checksum']==oracle(x['n'],x['rounds'],x['policy'])
            assert x['ns']>0 and x['allocs']==x['frees']==0
        med={v:statistics.median(x['ns'] for x in subset if x['name']==v) for v in NAMES}
        assert med==s['medians_ns']
        assert med['drop']/med['both']==s['placement_with_drop']
        groups.append({**s,'ns_per_frame':{v:med[v]/s['rounds'] for v in NAMES},
            'min_block_ratio':min(blockratios),'max_block_ratio':max(blockratios),
            'placement_faster_blocks':sum(x>1 for x in blockratios),
            'minimum_observation_ns':min(x['ns'] for x in subset)})
    proof=json.loads((out/'verification.json').read_text(encoding='utf-8'))
    assert proof['manifest_sha256']==sha(out/'manifest.json')
    assert len(proof['records'])==264 and proof['negative_controls']==8
    return {'profile':name,'artifact_hashes':len(m['hashes']),'stock_samples':len(rows),
        'verification_cases':len(proof['records']),'negative_controls':proof['negative_controls'],
        'pilot_samples':len(json.loads((out/'calibration.json').read_text(encoding='utf-8'))),
        'groups':groups}


def main():
    batches=[batch_report(name) for name in ('batch2','batch3')]
    legacy=json.loads((HERE/'target/batch2/replay.json').read_text(encoding='utf-8'))
    assert len(legacy)==384
    replay=[]
    for mode in ('gc','no_gc'):
        for policy in range(3):
            for n in (0,512):
                group=[x for x in legacy if x['mode']==mode and x['policy']==policy and x['n']==n]
                assert len(group)==32
                for block in range(8):
                    assert ''.join(x['arm'] for x in group if x['block']==block)==('ABBA' if block%2==0 else 'BAAB')
                med={v:statistics.median(x['ns'] for x in group if x['arm']==v) for v in 'AB'}
                replay.append({'mode':mode,'policy':policy,'n':n,'baseline_ns':med['A'],
                               'candidate_ns':med['B'],'baseline_over_candidate':med['A']/med['B']})
    diagnostics=[]
    for name,count in [('layout-replay',216),('gc-layout-replay',144),('setup-probe',200)]:
        folder=REPORT/name;rows=json.loads((folder/'samples.json').read_text(encoding='utf-8'))
        assert len(rows)==count
        result=json.loads((folder/'summary.json').read_text(encoding='utf-8'))
        for s in result['groups']:
            group=[x for x in rows if x['policy']==s['policy'] and x['n']==s['n']]
            med={v:statistics.median(x['ns'] for x in group if x['name']==v) for v in s['medians_ns']}
            assert med==s['medians_ns']
            for x in group:
                r=x.get('rounds',128)
                assert x['checksum']==oracle(x['n'],r,x['policy'])
        diagnostics.append({'profile':name,'samples':len(rows),'groups':result['groups']})
    # Source copies are immutable. Check that all production crate inputs still
    # match the snapshot used to build controls, while allowing report updates.
    source=json.loads((REPORT/'compiler-source-manifest.json').read_text(encoding='utf-8'))
    production={k:v for k,v in source.items() if k.startswith('crates/') or k in ('Cargo.toml','Cargo.lock')}
    root=HERE.parents[2]
    assert all(sha(root/k)==v for k,v in production.items())
    path=REPORT/'path-controls'
    path_rows=json.loads((path/'samples.json').read_text(encoding='utf-8'))
    path_summary=json.loads((path/'summary.json').read_text(encoding='utf-8'))
    assert len(path_rows)==392
    for study in ('legacy','setup'):
        for s in path_summary[study]:
            group=[x for x in path_rows if x['study']==study and x['policy']==s['policy'] and x['n']==s['n']]
            med={name:statistics.median(x['ns'] for x in group if x['name']==name) for name in s['medians_ns']}
            assert med==s['medians_ns']
            for x in group:assert x['checksum']==oracle(x['n'],x.get('rounds',128),x['policy'])
    for directory in ('path-controls','layout-replay','gc-layout-replay'):
        inputs=json.loads((REPORT/directory/'inputs.json').read_text(encoding='utf-8'))
        assert all(sha(p)==h for p,h in inputs.items())
    setup=json.loads((REPORT/'setup-probe/proof.json').read_text(encoding='utf-8'))
    assert all(sha(p)==h for p,h in setup['inputs'].items())
    total=sum(b['stock_samples'] for b in batches)+len(legacy)+sum(d['samples'] for d in diagnostics)+len(path_rows)
    assert total==3640
    result={'batches':batches,'legacy_replay':replay,'diagnostics':diagnostics,'path_controls':path_summary,
            'production_inputs_unchanged':len(production),'total_stock_samples':total}
    (REPORT/'verified-results.json').write_text(json.dumps(result,indent=2),encoding='utf-8')
    final=batches[1]
    lines=['# Corrected whole-batch factory medians','','Drop-only / both; eight samples per arm. Timings include checksum consumption.',
           '', '| Mode | Rows/frame | Drop-only ns/frame | Both ns/frame | Ratio | Blocks faster | Block ratio range |',
           '|---|---:|---:|---:|---:|---:|---:|']
    for s in final['groups']:
        if s['policy']==0:
            ns=s['ns_per_frame'];lines.append(f"| {s['mode']} | {s['n']} | {ns['drop']:.2f} | {ns['both']:.2f} | {s['placement_with_drop']:.3f} | {s['placement_faster_blocks']}/8 | {s['min_block_ratio']:.3f}–{s['max_block_ratio']:.3f} |")
    (HERE/'MEDIANS.md').write_text('\n'.join(lines)+'\n',encoding='utf-8')
    print(json.dumps({'stock':total,'profiles':len(batches)+len(diagnostics)+2,
        'production_inputs_unchanged':len(production),'hashes':[x['artifact_hashes'] for x in batches]}))


if __name__=='__main__':main()
