"""Final-pin orchestration; preserve every earlier cohort and script unchanged."""
from pathlib import Path
import argparse,importlib.util,json
HERE=Path(__file__).resolve().parent;ROOT=HERE.parents[2];FINAL=ROOT/'reports/dynamic-call-context/tn-delivery.exe'
def load(name):
 s=importlib.util.spec_from_file_location('delivery_'+name,HERE/(name+'.py'));m=importlib.util.module_from_spec(s);s.loader.exec_module(m)
 if hasattr(m,'NEW'):m.NEW=FINAL
 if hasattr(m,'ctx'):m.ctx.NEW=FINAL
 return m
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('family',choices=['native','ecs','cli']);p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path);p.add_argument('--blocks',type=int,default=8);a=p.parse_args();m=load({'native':'run','ecs':'ecs','cli':'cli'}[a.family]);out=a.out.resolve()
 if a.action=='prepare':
  m.prepare(out);manifest=json.loads((out/'manifest.json').read_text(encoding='utf-8'))
  import hashlib
  sources=list(HERE.glob('*.py'))+[ROOT/n for n in ('crates/analyses/src/mir_loop_calls.rs','crates/analyses/src/mir_loop_dynamic.rs','crates/codegen-llvm/src/lib.rs','crates/codegen-llvm/src/body.rs','crates/codegen-llvm/src/dynamic_loops.rs','crates/codegen-llvm/src/runtime.rs','crates/driver/src/pipeline.rs')]
  for path in sources:manifest['hashes'][str(path)]=hashlib.sha256(path.read_bytes()).hexdigest()
  manifest['campaign']={'compiler':str(FINAL),'family':a.family,'wrapper':str(Path(__file__))};(out/'manifest.json').write_text(json.dumps(manifest,indent=2),encoding='utf-8')
 elif a.family=='native':m.measure(out,a.blocks)
 else:m.measure(out)
