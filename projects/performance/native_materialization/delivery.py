"""Run the frozen harness with the refined delivery compiler, preserving cohort1."""
from pathlib import Path
import argparse, importlib.util, json
HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path);p.add_argument('--cli',action='store_true');a=p.parse_args()
spec=importlib.util.spec_from_file_location('cohort',HERE/('cli.py' if a.cli else 'run.py'));cohort=importlib.util.module_from_spec(spec);spec.loader.exec_module(cohort)
bench=cohort.bench if a.cli else cohort
bench.PINS['candidate']=ROOT/'reports/native-aggregate-54/tn-delivery.exe'
out=a.out.resolve();getattr(cohort,a.action)(out)
if a.action=='prepare':
    path=out/'manifest.json';m=json.loads(path.read_text(encoding='utf-8'));m['hashes'][str(Path(__file__).resolve())]=bench.sha(Path(__file__));m['execution_wrapper']='delivery.py selects tn-delivery.exe; original candidate/cohort retained';path.write_text(json.dumps(m,indent=2),encoding='utf-8')
