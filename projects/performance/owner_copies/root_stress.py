"""Verification-only collections at intermediate states of the existing IR prototype."""
import argparse
import importlib.util
import json
from pathlib import Path
import re

HERE=Path(__file__).resolve().parent
spec=importlib.util.spec_from_file_location('root_probe_bench',HERE/'run.py')
bench=importlib.util.module_from_spec(spec);spec.loader.exec_module(bench)


def main(base):
    source=base/'construct/sret';original=json.loads((source/'manifest.json').read_text())
    assert all(bench.sha(p)==h for p,h in original['hashes'].items())
    out=base/'root_stress';out.mkdir(exist_ok=False)
    poll=out/'poll.c'
    poll.write_bytes(b'#include <stdint.h>\nvoid tn_gc_collect(void);\nvoid root_poll(void){static uint64_t ticks;if(++ticks%509==0)tn_gc_collect();}\n')
    poll_obj=out/'poll.o';bench.command(['clang','-O2','-Wall','-Wextra','-Werror','-c',poll,'-o',poll_obj],out/'poll-build.log')
    m={'hashes':dict(original['hashes']),'checks':[], 'scope':'GC intermediate-state stress, no performance measurement.'}
    for p in (Path(__file__).resolve(),poll,poll_obj):m['hashes'][str(p)]=bench.sha(p)
    for key,entry in original['bins'].items():
        if entry['mode']!='gc':continue
        raw=Path(entry['ir']).read_text(encoding='utf-8');symbol=original['transforms'][key]['symbol']
        match=re.search(rf'^define dso_local void @{symbol}\([^\n]*\)[^\n]*\{{\n.*?^\}}',raw,re.M|re.S);assert match
        lines=[];collects=polls=0
        for line in match[0].splitlines():
            if re.match(r'^  (br |ret void)',line):
                lines.append('  call void @root_poll()');polls+=1
            if line.startswith('  ret void'):
                lines.append('  call void @tn_gc_collect()');collects+=1
            lines.append(line)
            if re.match(r'^  (?:%\w+ = )?call ',line):
                lines.append('  call void @tn_gc_collect()');collects+=1
        assert collects>2 and polls>2
        raw=raw[:match.start()]+'\n'.join(lines)+raw[match.end():]
        # Extra collector calls synchronize; do not keep the original nosync claim.
        raw=re.sub(r'\bnosync\b','',raw)
        at=raw.index('declare ')
        raw=raw[:at]+'declare void @tn_gc_collect()\ndeclare void @root_poll()\n'+raw[at:]
        runtime,=(base/('gc-'+entry['kind']+'-rt')).glob('*.o')
        for opt in (0,2):
            tag=f'{key}-O{opt}';ll=out/(tag+'.ll');ll.write_bytes(raw.encode());exe=out/(tag+'.exe')
            flags=[f'-O{opt}',*bench.FLAGS[1:]]
            bench.command(['clang',ll,runtime,*flags,base/'support.o',poll_obj,'-o',exe],out/(tag+'-build.log'))
            for p in (ll,exe,runtime):m['hashes'][str(p)]=bench.sha(p)
            new={**entry,'exe':str(exe)}
            for n in (0,1,17):
                row=bench.execute(out,new,n,3,0,f'verify-{tag}-n{n}')
                if entry['kind']=='counted':assert row['allocs']==3 and row['frees']==0,row
                m['checks'].append({'key':tag,'n':n,'static_collect_sites':collects,'static_poll_sites':polls,**row})
            print('Root stress verified',tag,flush=True)
    assert len(m['checks'])==24
    assert all(bench.sha(p)==h for p,h in m['hashes'].items())
    (out/'manifest.json').write_text(json.dumps(m,indent=2))


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--out',type=Path,default=HERE/'target/final1');main(p.parse_args().out.resolve())
