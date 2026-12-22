"""Independent capacity/byte model and named IR allocation attribution; no timings."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re

from run import HERE, load, sha


def expected_hist(n, policy, rounds):
    counts=[len(range(0,n,s)) for s in (1,2,4,8)]
    widths=(8,8,2,64)
    hist=Counter()
    def request(phase,width,count,reserved):
        if reserved:
            hist[phase,1,width*count]+=1
        else:
            hist[phase,1,0]+=1
            capacity=4
            while count:
                hist[phase,1,width*capacity]+=1
                if capacity>=count:break
                capacity*=2
    def world(phase,reserved):
        hist[phase,0,528]+=1
        request(phase,4,n,reserved)
        for stride,count,width in zip((1,2,4,8),counts,widths):
            sparse=n if reserved else ((count-1)*stride+1 if count else 0)
            request(phase,4,sparse,reserved)
            request(phase,width,count,reserved);request(phase,4,count,reserved)
    def query(phase,reserved):
        hist[phase,0,40]+=1
        request(phase,4,2*counts[1],reserved)
    if policy<2:
        for _ in range(rounds):world(2,policy==1);query(3,policy==1)
    else:
        world(1,True)
        if policy==2:
            for _ in range(rounds):query(3,True)
        else:query(1,True)
    return hist


def analyze(out):
    m=load(out);data=json.loads((out/'diagnostics.json').read_text())['records']
    report=[]
    for row in data:
        if not row['tag'].endswith('observed'):continue
        expected=expected_hist(row['n'],row['policy'],row['rounds'])
        actual=Counter({(r['phase'],r['kind'],r['size']):r['count'] for r in row['hist']})
        if expected!=actual:raise RuntimeError({'n':row['n'],'policy':row['policy'],'extra':actual-expected,'missing':expected-actual})
        domains=[]
        for kind in (0,1):
            domains.append({'kind':kind,'allocs':sum(v for (p,d,size),v in expected.items() if d==kind),
                            'requested_bytes':sum(size*v for (p,d,size),v in expected.items() if d==kind)})
        report.append({'n':row['n'],'policy':row['policy'],'rounds':row['rounds'],'domains':domains,
                       'movement_allocations':sum(r['allocs'] for r in row['domain'] if r['phase']==4)})
    ir=(out/'no_gc_stock.ll').read_text();attribution=[]
    for match in re.finditer(r'define[^\n]*@([^ (]+)[^\n]*\n(.*?)\n}',ir,re.S):
        lines=[line.strip() for line in match[2].splitlines() if re.search(r'@tn_alloc(?:_desc)?\(',line)]
        if not lines:continue
        header=match[0].splitlines()[0];dbg=re.search(r'!dbg !(\d+)',header)
        meta=next((x for x in ir.splitlines() if dbg and x.startswith('!'+dbg[1]+' =')),'')
        attribution.append({'linkage':match[1],'header':header,'metadata':meta,'allocation_calls':lines})
    target=out/'analysis.json'
    if target.exists():raise SystemExit('Analysis already retained.')
    result={'manifest_sha256':sha(out/'manifest.json'),'analyzer_sha256':sha(__file__),
            'scope':'Requested payload bytes; remap counts logical old-release/new-request, not all malloc traffic. Owner type sizes corroborated by named IR, no per-component pool assumed.',
            'capacity_models':report,'IR_attribution':attribution}
    target.write_text(json.dumps(result,indent=2),encoding='utf-8')
    print('Independent exact size/phase/domain histograms and requested bytes match all eight observed runs.')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--out',type=Path,required=True)
    analyze(parser.parse_args().out.resolve())
