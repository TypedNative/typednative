"""Prove per-row validation catches a checksum-preserving construction error."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

from study import HERE, ROOT, Case, command, environment


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tn',type=Path,default=ROOT/'reports/ecs-implementation/tn-final.exe')
    args=parser.parse_args();args.tn=args.tn.resolve()
    out=HERE/'target';text=(HERE/'variants.tn').read_text(encoding='utf-8')
    start=text.index('function grow8(');end=text.index('function scalar_growth8(',start)
    body=text[start:end];needle='expose_buffer(write a);'
    assert body.count(needle)==1
    wrong='''if(verify && n>=2) {
      let write rows=a.slice_mut();let saved=rows[0];rows[0]=rows[1];rows[1]=saved;
    }
    '''
    body=body.replace(needle,wrong+needle)
    src=out/'wrong_rows.tn';src.write_text(text[:start]+body+text[end:],encoding='utf-8')
    exe=out/'wrong_rows.exe'
    command([args.tn,'build','-O2','--no-gc',src,'--link',out/'support.obj','-o',exe],out/'wrong_rows_build.log')
    c=Case('wrong_rows',10,17,1,8,12)
    p=subprocess.run([str(exe)],env=environment(c),capture_output=True,text=True)
    (out/'wrong_rows_run.log').write_text(p.stdout+p.stderr,encoding='utf-8')
    assert p.returncode!=0 and 'assert' in p.stderr.lower()
    before=[i%251 for i in range(c.n)]
    after=before.copy();after[0],after[1]=after[1],after[0]
    assert sum(before)==sum(after) and before!=after
    (out/'negative_control.json').write_text(json.dumps({'exit':p.returncode,'control':'swap first two rows; checksum unchanged, full-field check fails',
          'source_sha256':hashlib.sha256(src.read_bytes()).hexdigest(),'baseline_sha256':hashlib.sha256(text.encode()).hexdigest()},indent=2))
    print('PASS: row permutation preserves checksum but fails full-field validation')


if __name__=='__main__':main()
