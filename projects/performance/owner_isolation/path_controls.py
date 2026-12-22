"""A/A image-path controls for the two causal probes; no new code generation."""
import json
import os
import statistics

from run import HERE, REPORT, balanced, command, execute, load, parse, sha


def main():
    out=REPORT/'path-controls';out.mkdir()
    old=HERE.parent/'owner_returns/target'
    original={label:load(old/label) for label in ('baseline_v2','candidate_v2')}
    layout=REPORT/'assembly/layout48';setup=REPORT/'setup-probe'
    legacy={'none':original['baseline_v2']['bins']['no_gc_stock']['path'],
            'drop':original['candidate_v2']['bins']['no_gc_stock']['path'],
            'owner':str(layout/'candidate-no_gc-roundtrip.exe'),
            'both':str(layout/'candidate-no_gc-pad48.exe')}
    # Labels in this diagnostic encode balanced positions, not compiler factors.
    names={'none':'baseline','drop':'candidate-original-path',
           'owner':'candidate-roundtrip','both':'candidate-pad48'}
    info={label:{'exe':str(setup/(label+'.exe'))} for label in (
        'drop-original','both-original','drop-skip','both-skip','padded-skip')}
    inputs={str(path):sha(path) for path in [*legacy.values(),*[v['exe'] for v in info.values()]]}
    (out/'inputs.json').write_text(json.dumps(inputs,indent=2),encoding='utf-8')
    a_rows=[];a_summary=[]
    for policy in range(3):
        for n in (0,512):
            for name,exe in legacy.items():
                env={**os.environ,'OR_N':str(n),'OR_ROUNDS':'3','OR_CASE':str(policy),
                     'OR_TIMING':'0','OR_MUTATE':'0'}
                text=command([exe],out/f'legacy-verify-{name}-p{policy}-n{n}.log',env)
                assert parse(text,n,3,policy,True)['ns']==0
            group=[]
            for block in range(8):
                for position,name in enumerate(balanced(block)):
                    env={**os.environ,'OR_N':str(n),'OR_ROUNDS':'128','OR_CASE':str(policy),
                         'OR_TIMING':'1','OR_MUTATE':'0'}
                    text=command([legacy[name]],out/f'legacy-p{policy}-n{n}-b{block}-s{position}.log',env)
                    row=parse(text,n,128,policy,True)
                    item={'study':'legacy','policy':policy,'n':n,'block':block,'position':position,
                          'name':names[name],**row};group.append(item);a_rows.append(item)
            med={label:statistics.median(x['ns'] for x in group if x['name']==label) for label in names.values()}
            a_summary.append({'policy':policy,'n':n,'medians_ns':med})
    batch=load(HERE/'target/batch2')
    old_summary=json.loads((HERE/'target/batch2/summary.json').read_text(encoding='utf-8'))
    rounds={(x['policy'],x['n']):x['rounds'] for x in old_summary if x['mode']=='gc'}
    b_rows=[];b_summary=[];labels=list(info)
    for policy,n in ((0,17),(0,4096),(1,4096),(2,4096)):
        for name,entry in info.items():execute(out,entry,n,3,policy,f'setup-verify-{name}-p{policy}-n{n}')
        group=[];r=rounds[policy,n]
        for block in range(10):
            order=[labels[(i+block%5)%5] for i in (0,1,4,2,3)]
            if block>=5:order.reverse()
            for position,name in enumerate(order):
                row=execute(out,info[name],n,r,policy,f'setup-p{policy}-n{n}-b{block}-s{position}',True)
                item={'study':'setup','policy':policy,'n':n,'rounds':r,'block':block,
                      'position':position,'name':name,**row};group.append(item);b_rows.append(item)
        med={label:statistics.median(x['ns'] for x in group if x['name']==label) for label in labels}
        b_summary.append({'policy':policy,'n':n,'rounds':r,'medians_ns':med,
            'with_prelude_same_directory':med['drop-original']/med['both-original'],
            'without_prelude':med['drop-skip']/med['both-skip'],
            'without_prelude_and_padding':med['drop-skip']/med['padded-skip']})
    assert all(sha(p)==h for p,h in inputs.items())
    result={'legacy':a_summary,'setup':b_summary,'positive_verification':44,
            'legacy_samples':len(a_rows),'setup_samples':len(b_rows)}
    (out/'samples.json').write_text(json.dumps(a_rows+b_rows,indent=2),encoding='utf-8')
    (out/'summary.json').write_text(json.dumps(result,indent=2),encoding='utf-8')
    print(json.dumps(result))


if __name__=='__main__':main()
