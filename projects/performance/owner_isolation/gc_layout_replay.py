"""Follow up the observed large GC fill control, without changing the workload."""
import itertools
import json
from pathlib import Path
import statistics

from run import HERE, REPORT, execute, load, sha


def main():
    batch=HERE/'target/batch2';m=load(batch)
    layout=REPORT/'assembly/batch-gc-layout'
    proof=json.loads((layout/'manifest.json').read_text(encoding='utf-8'))
    assert proof['padding_bytes']==48 and not proof['baseline_map_mismatches']
    assert all(proof[k] for k in ('roundtrip_saved_text_equal','roundtrip_normalized_image_equal',
        'reference_map_saved_text_equal','object_text_equal_after_removing_padding',
        'object_relocations_equal_after_address_adjustment'))
    assert sha(proof['exe'])==proof['exe_sha256']
    assert all(sha(p)==h for p,h in proof['inputs'].items())
    out=REPORT/'gc-layout-replay';out.mkdir()
    infos={'drop':m['bins']['drop-gc-stock'],'both':m['bins']['both-gc-stock'],
           'pad48':{**m['bins']['both-gc-stock'],'exe':proof['exe']}}
    inputs={str(Path(__file__).resolve()):sha(__file__),str(layout/'manifest.json'):sha(layout/'manifest.json'),
            **{str(v['exe']):sha(v['exe']) for v in infos.values()}}
    (out/'inputs.json').write_text(json.dumps(inputs,indent=2),encoding='utf-8')
    groups=[(0,17),(0,4096),(1,4096),(2,4096)]
    old=json.loads((batch/'summary.json').read_text(encoding='utf-8'))
    rounds={(r['policy'],r['n']):r['rounds'] for r in old if r['mode']=='gc'}
    for name,info in infos.items():
        for policy,n in groups:
            execute(out,info,n,3,policy,f'verify-{name}-p{policy}-n{n}')
    execute(out,infos['pad48'],17,2,0,'negative-pad48',mutate=True)
    rows=[];summaries=[];orders=list(itertools.permutations(infos))
    for policy,n in groups:
        group=[];r=rounds[policy,n]
        for block in range(12):
            for position,name in enumerate(orders[block%6]):
                row=execute(out,infos[name],n,r,policy,f'stock-p{policy}-n{n}-b{block}-s{position}',True)
                item={'policy':policy,'n':n,'rounds':r,'block':block,'position':position,'name':name,**row}
                rows.append(item);group.append(item)
        med={name:statistics.median(x['ns'] for x in group if x['name']==name) for name in infos}
        summaries.append({'policy':policy,'n':n,'rounds':r,'medians_ns':med,
                          'drop_over_both':med['drop']/med['both'],'drop_over_pad48':med['drop']/med['pad48']})
    assert all(sha(p)==h for p,h in inputs.items())
    load(batch)
    (out/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8')
    (out/'summary.json').write_text(json.dumps({'positive_verification':12,'negative_controls':1,
        'stock_samples':len(rows),'groups':summaries},indent=2),encoding='utf-8')
    print(json.dumps(summaries))


if __name__=='__main__':main()
