"""Causal layout probe: old baseline, old candidate, candidate with 48-byte gap."""
import itertools
import json
import os
from pathlib import Path
import statistics

from run import ROOT, HERE, REPORT, command, load, parse, sha


def main():
    out=REPORT/'layout-replay'
    out.mkdir()  # Do not replace measurements.
    layout=REPORT/'assembly/layout48'
    proof=json.loads((layout/'manifest.json').read_text(encoding='utf-8'))
    assert proof['padding_bytes']==48 and not proof['baseline_map_mismatches']
    assert all(proof[k] for k in ('roundtrip_saved_text_equal','roundtrip_normalized_image_equal',
                                 'object_text_equal_after_removing_padding',
                                 'object_relocations_equal_after_address_adjustment'))
    outputs=json.loads((layout/'outputs.json').read_text(encoding='utf-8'))
    assert all(sha(layout/name)==h for name,h in outputs.items())
    previous=HERE.parent/'owner_returns/target'
    old={label:load(previous/label) for label in ('baseline_v2','candidate_v2')}
    exes={'baseline':old['baseline_v2']['bins']['no_gc_stock']['path'],
          'candidate':old['candidate_v2']['bins']['no_gc_stock']['path'],
          'pad48':proof['exe']}
    inputs={str(Path(path)):sha(path) for path in exes.values()}
    (out/'inputs.json').write_text(json.dumps(inputs,indent=2),encoding='utf-8')
    # Validate every field before any clock, including the newly linked image.
    positive=0
    for name,exe in exes.items():
        for policy in range(3):
            for n in (0,1,17,512,4096):
                env={**os.environ,'OR_N':str(n),'OR_ROUNDS':'3','OR_CASE':str(policy),
                     'OR_TIMING':'0','OR_MUTATE':'0'}
                text=command([exe],out/f'verify-{name}-p{policy}-n{n}.log',env)
                row=parse(text,n,3,policy,True);assert row['ns']==0;positive+=1
    env={**os.environ,'OR_N':'17','OR_ROUNDS':'2','OR_CASE':'0','OR_TIMING':'0','OR_MUTATE':'1'}
    text=command([exes['pad48']],out/'negative-pad48.log',env,73)
    assert 'field mismatch' in text
    orders=list(itertools.permutations(exes));rows=[];summaries=[]
    for policy in range(3):
        for n in (0,512):
            group=[]
            for block in range(12):
                for position,name in enumerate(orders[block%6]):
                    env={**os.environ,'OR_N':str(n),'OR_ROUNDS':'128','OR_CASE':str(policy),
                         'OR_TIMING':'1','OR_MUTATE':'0'}
                    text=command([exes[name]],out/f'stock-p{policy}-n{n}-b{block}-s{position}.log',env)
                    row=parse(text,n,128,policy,True)
                    assert row['ns']>0 and row['allocs']==row['frees']==0
                    item={'policy':policy,'n':n,'block':block,'position':position,'name':name,**row}
                    rows.append(item);group.append(item)
            med={name:statistics.median(x['ns'] for x in group if x['name']==name) for name in exes}
            summaries.append({'policy':policy,'n':n,'medians_ns':med,
                              'baseline_over_candidate':med['baseline']/med['candidate'],
                              'baseline_over_pad48':med['baseline']/med['pad48']})
    assert all(sha(path)==h for path,h in inputs.items())
    (out/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8')
    (out/'summary.json').write_text(json.dumps({'positive_verification':positive,
        'negative_controls':1,'stock_samples':len(rows),'groups':summaries},indent=2),encoding='utf-8')
    print(json.dumps(summaries))


if __name__=='__main__':main()
