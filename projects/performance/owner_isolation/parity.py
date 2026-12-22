"""Check historical pins against the matching same-source matrix endpoints."""
from pathlib import Path
import hashlib
import json
import os
import re
import subprocess

ROOT=Path(__file__).resolve().parents[3]
REPORT=ROOT/'reports/owner-isolation'
BATCH=ROOT/'projects/performance/owner_isolation/target/batch2'


def main():
    out=REPORT/'historical-parity'
    out.mkdir()  # Immutable evidence: an existing directory is an error.
    m=json.loads((BATCH/'manifest.json').read_text(encoding='utf-8'))
    results=[]
    for endpoint,pin in [('none','tn-baseline.exe'),('both','tn-final.exe')]:
        compiler=ROOT/'reports/ecs-owner-returns'/pin
        for mode in ('gc','no_gc'):
            key=endpoint+'-'+mode;info=m['bins'][key+'-stock']
            cmd=[compiler,'build','--backend','llvm','-O2','--emit-llvm',BATCH/'source/stock.tn',
                 '--link',info['helper'],'-o',out/(key+'.exe')]
            if mode=='no_gc':cmd.append('--no-gc')
            env={**os.environ,'TN_INCR_DIR':str(out/(key+'-cache')),
                 'TN_RUNTIME_CACHE_DIR':str(out/(key+'-runtime'))}
            p=subprocess.run([str(x) for x in cmd],cwd=ROOT,env=env,capture_output=True,text=True,timeout=180)
            (out/(key+'.ll')).write_text(p.stdout,encoding='utf-8')
            (out/(key+'.stderr')).write_text(p.stderr,encoding='utf-8')
            assert p.returncode==0,p.stderr
            matrix=Path(info['ir']).read_text(encoding='utf-8')
            def functions(text):
                entries={}
                for match in re.finditer(r'^(define[^\n]*@([^ (]+)[^\n]*\n.*?^})',text,re.M|re.S):
                    body=re.sub(r',? !dbg !\d+','',match[1])
                    body=re.sub(r',? !llvm.loop !\d+','',body)
                    entries[match[2]]=body
                return entries
            a,b=functions(p.stdout),functions(matrix)
            different=[name for name in set(a)|set(b) if a.get(name)!=b.get(name)]
            results.append({'endpoint':endpoint,'mode':mode,'raw_llvm_equal':p.stdout==matrix,
                'functions_compared':len(set(a)|set(b)),
                'function_differences_ignoring_debug_and_loop_ids':different,
                'historical_compiler_sha256':hashlib.sha256(compiler.read_bytes()).hexdigest(),
                'native_execution':False})
    (out/'results.json').write_text(json.dumps(results,indent=2),encoding='utf-8')
    print(json.dumps(results))
    assert all(x['raw_llvm_equal'] for x in results), 'Inspect LLVM differences before treating endpoints as historical equivalents.'


if __name__=='__main__':main()
