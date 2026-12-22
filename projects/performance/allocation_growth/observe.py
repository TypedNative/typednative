"""Reuse the separate single-mutator observer on the growth study IR."""
import json
from pathlib import Path
import sys

from study import HERE, PROJECT, Case, case, execute, buffer_model, command, environment, parse, validate
sys.path.insert(0,str(PROJECT))
from diagnose import validate_diag


def main():
    out=HERE/'target';base=PROJECT/'target/diagnostics'
    bins={}
    for mode in ['gc','no_gc']:
        exe=out/f'observed_{mode}.exe'
        command(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-Wno-override-module',out/f'{mode}.ll',
                 base/f'observer_{mode}.obj',out/'support.obj','-o',exe])
        bins[mode]=exe
    results={}
    for w in [1,8]:
        for kind in [9,10,11]:
            for variant in [0,2]:
                for mode in ['gc','no_gc']:
                    c=case(w,kind,variant)
                    rows=[]
                    for i in range(3):
                        output=command([bins[mode]],env=environment(c))
                        key=f'w{w}_cap{kind}_variant{variant}_{mode}'
                        (out/f'{key}_{i}.log').write_text(output,encoding='utf-8')
                        validate(c,parse(output))
                        stats=json.loads(next(line[9:] for line in output.splitlines() if line.startswith('ecs_diag ')))
                        validate_diag(stats,mode)
                        hist={domain:{} for domain in ['gc','system']}
                        for line in output.splitlines():
                            if line.startswith('hist_'):
                                domain,sz,count=line.split();hist[domain[5:]][int(sz[5:])]=int(count[6:])
                        assert sum(hist['gc'].values())==stats['gc_allocs']
                        assert sum(hist['system'].values())==stats['system_allocs']
                        model=buffer_model(c.n,c.kind)
                        payload=sum(max(cap*w*8,1) for cap in model['capacities'])*c.rounds
                        if variant==0:payload+=c.n*c.rounds*w*8
                        assert stats['gc_alloc_bytes']+stats['system_alloc_bytes']==payload,(key,stats,payload)
                        assert stats['gc_allocs']+stats['system_allocs']==(model['blocks']+(c.n if variant==0 else 0))*c.rounds
                        rows.append({'stats':stats,'histogram':hist,'expected_payload_bytes':payload})
                    results[key]=rows
    (out/'observations.json').write_text(json.dumps({'note':'Whole-process diagnostic runtime copies, not stock throughput; no setup allocations in these standalone workloads. Payload bytes exclude runtime/malloc metadata.','cases':results},indent=2),encoding='utf-8')
    print('PASS: 72 diagnostic executions reconcile exact block counts and payload-byte formulas',flush=True)


if __name__=='__main__':main()
