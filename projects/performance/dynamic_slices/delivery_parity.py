"""Re-emit the measured sources with the delivery compiler; retain exact raw IR evidence."""
from pathlib import Path
import hashlib,json,os,subprocess
ROOT=Path(__file__).resolve().parents[3]
OUT=ROOT/'projects/performance/dynamic_slices/target/parity4'
MEASURED=ROOT/'projects/performance/dynamic_slices/target/final1'
TN=ROOT/'reports/dynamic-loops/tn-delivery-final.exe'
if __name__=='__main__':
 OUT.mkdir(parents=True,exist_ok=False);rows=[]
 for kind in ('f32','f64'):
  src=MEASURED/(kind+'.tn')
  for mem in ('gc','no_gc'):
   for mode in ('0','1'):
    key=f'{kind}-{mem}-{mode}'
    env={**os.environ,'TN_EXPERIMENTAL_DYNAMIC_LOOPS':mode,'TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_INCR_DIR':str(OUT/('cache-'+key))}
    cmd=[str(TN),'check','-O2','--emit-mir','--emit-llvm',str(src)]+(['--no-gc'] if mem=='no_gc' else [])
    result=subprocess.run(cmd,capture_output=True,env=env,timeout=300)
    (OUT/(key+'.out')).write_bytes(result.stdout);(OUT/(key+'.err')).write_bytes(result.stderr)
    assert result.returncode==0,(key,result.stderr[-1200:])
    raw=result.stdout[result.stdout.index(b'; ModuleID'):].replace(b'\r\n',b'\n')
    assert raw.rstrip(b'\n')==(MEASURED/(key+'.ll')).read_bytes().replace(b'\r\n',b'\n').rstrip(b'\n'),key
    rows.append({'key':key,'source_sha256':hashlib.sha256(src.read_bytes()).hexdigest(),'raw_sha256':hashlib.sha256(raw).hexdigest()})
 data={'compiler_sha256':hashlib.sha256(TN.read_bytes()).hexdigest(),'rows':rows}
 (OUT/'results.json').write_text(json.dumps(data,indent=2),encoding='utf-8');print('8/8 measured-source final LLVM modules identical after explicit CLI line endings and final newline normalization')
