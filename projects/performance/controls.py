"""Executable negative controls; isolated copies, no production source mutation."""
import argparse
import json
import os
from pathlib import Path
import subprocess

from run import ROOT, HERE, Case, command, environment, self_test
from generate_tn import generate


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tn',type=Path,default=ROOT/'reports/ecs-implementation/tn-final.exe')
    args=parser.parse_args();args.tn=args.tn.resolve()
    self_test();generate()
    out=HERE/'target/controls';out.mkdir(parents=True,exist_ok=True)
    obj=out/('support.obj' if os.name=='nt' else 'support.o')
    command(['clang','-O2','-D_CRT_SECURE_NO_WARNINGS','-c',HERE/'support.c','-o',obj])
    text=(HERE/'bench.tn').read_text(encoding='utf-8')
    begin=text.index('function records8(');end=text.index('function growth8(',begin)
    body=text[begin:end];needle='v.words[0] = v.words[0] + 1;'
    assert body.count(needle)==1
    body=body.replace(needle,needle+' let saved=v.words[1]; v.words[1]=v.words[2]; v.words[2]=saved;')
    src=out/'permuted.tn';src.write_text(text[:begin]+body+text[end:],encoding='utf-8')
    exe=out/'permuted.exe'
    command([args.tn,'build','-O2','--no-gc',src,'--link',obj,'-o',exe],out/'permuted-build.log')
    p=subprocess.run([str(exe)],env=environment(Case('permuted',6,17,1,8)),capture_output=True,text=True)
    (out/'permuted-run.log').write_text(p.stdout+p.stderr,encoding='utf-8')
    assert p.returncode!=0 and 'assert' in p.stderr.lower()
    results={'permuted_fields':{'exit':p.returncode,'guard':'every field; checksum alone is unchanged'}}
    for name,expression in [('add_overflow','checked_add(UINT64_MAX,1)'),('mul_overflow','checked_mul(UINT64_MAX,2)')]:
        text=(HERE/'bench.c').read_text(encoding='utf-8')
        assert text.count('int main(void) {')==1
        src=out/f'{name}.c';src.write_text(text.replace('int main(void) {',f'int main(void) {{ {expression};'),encoding='utf-8')
        exe=out/f'{name}.exe'
        command(['clang','-O2','-D_CRT_SECURE_NO_WARNINGS',src,obj,'-o',exe],out/f'{name}-build.log')
        p=subprocess.run([str(exe)],capture_output=True,text=True)
        (out/f'{name}-run.log').write_text(p.stdout+p.stderr,encoding='utf-8')
        assert p.returncode!=0 and 'invalid benchmark input' in p.stderr
        results[name]={'exit':p.returncode,'guard':'checked C payload arithmetic'}
    (out/'results.json').write_text(json.dumps(results,indent=2),encoding='utf-8')
    print('PASS: wrong result, checksum-preserving field permutation, C add/multiply overflow controls')


if __name__=='__main__':main()
