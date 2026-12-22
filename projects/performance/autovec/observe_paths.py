"""Separate optimized-IR observer: which runtime aliases enter vector code?"""
import hashlib
import json
from pathlib import Path
import re
import subprocess
from run import HERE,command,function,oracle,source_hashes


def main():
    base=HERE/'target/final_reviewed';out=HERE/'target/paths';out.mkdir(parents=True,exist_ok=True)
    manifest=json.loads((base/'manifest.json').read_text())
    for path,digest in manifest['hashes'].items():assert hashlib.sha256(Path(path).read_bytes()).hexdigest()==digest
    source='''
#define main av_driver_main
#include "DRIVER"
#undef main
static unsigned long long paths[4];
void av_vector_path(int kind){assert(kind>=1&&kind<=3);paths[kind]++;}
int main(int argc,char**argv){int result=av_driver_main(argc,argv);printf("paths=%llu,%llu,%llu\\n",paths[1],paths[2],paths[3]);return result;}
'''.replace('DRIVER',(HERE/'driver.c').as_posix())
    c=out/'observer.c';c.write_text(source,encoding='utf-8')
    records=[]
    for profile in ['generic','native']:
        ir=(base/f'{profile}_hint_optimized.ll').read_text()
        for kind,name in [(1,'axpy'),(2,'inplace'),(3,'offset')]:
            original=function(ir,'av_'+name);lines=original.splitlines();indices=[]
            for i,line in enumerate(lines):
                if re.match(r'^vector\.ph\w*:',line):
                    j=i+1
                    while j<len(lines) and (not lines[j].strip() or lines[j].lstrip().startswith((';','#dbg_')) or '= phi ' in lines[j]):j+=1
                    indices.append(j)
            assert indices,(profile,name)
            for j in reversed(indices):lines.insert(j,f'  call void @av_vector_path(i32 {kind})')
            ir=ir.replace(original,'\n'.join(lines))
        ir+='\ndeclare void @av_vector_path(i32)\n'
        ll=out/f'{profile}.ll';ll.write_text(ir,encoding='utf-8');exe=out/f'{profile}.exe'
        # Optimized SSA/control flow is frozen; do not re-run vectorization after
        # adding an observer call. These executables never provide timings.
        command(['clang','-O0','-ffp-contract=off','-fno-slp-vectorize','-Wno-override-module',ll,c,base/f'runtime_{profile}.obj',base/'support.obj','-o',exe],out/f'{profile}-build.log')
        for kind,scenario in [(1,0),(1,1),(2,0),(3,0),(3,1),(3,2),(3,3)]:
            for n in [0,257]:
                case=(kind,n,1,scenario,0)
                p=subprocess.run([str(exe),*map(str,case)],capture_output=True,text=True,timeout=15)
                assert p.returncode==0,(case,p.stdout,p.stderr)
                lines=p.stdout.splitlines();hash_match=re.match(r'hash=(\d+)',lines[0]);assert hash_match and int(hash_match[1])==oracle(*case)[0]
                counts=list(map(int,lines[1].removeprefix('paths=').split(',')))
                chosen=counts[kind-1]>0
                if n==0 or (kind==3 and scenario==1):assert not chosen,(profile,case,counts)
                if n>0 and kind in (1,2):assert chosen,(profile,case,counts)
                records.append({'profile':profile,'case':list(case),'vector_path':chosen,'counts':counts,'hash':int(hash_match[1])})
    (out/'results.json').write_text(json.dumps(records,indent=2))
    paths=[Path(__file__),c,*out.glob('*.ll'),*out.glob('*.exe')]
    (out/'hashes.json').write_text(json.dumps({str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},indent=2))
    print('PASS:',len(records),'separate path observations; direct pointwise vectorizes, forward dependence falls back, other alias choices recorded, empty loops no-op')


if __name__=='__main__':main()
