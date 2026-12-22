"""CPU-quiet same-source frontend+MIR+LLVM emission timing (no native linker)."""
from pathlib import Path
import hashlib,json,os,statistics,subprocess,time
ROOT=Path(__file__).resolve().parents[3]
OUT=ROOT/'projects/performance/bounds_effects/target/compile_isolated'
PINS={'old':ROOT/'reports/bounds-effects/tn-delivery-final.exe','new':ROOT/'reports/bounds-effects/tn-delivery-final.exe'}
CASES={'small':ROOT/'projects/performance/bounds_effects/target/final2/scalar_calls.tn','ecs':ROOT/'projects/performance/ecs_churn/target/owner-i4-1/gc-stock/bench.tn'}
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
if __name__=='__main__':
    gate=ROOT/'reports/bounds-effects'
    status=(gate/'nextest-final.exit').read_text().strip()
    if status!='0':
        # The only full-run failure was a test-only PE relink byte-equality
        # assumption; the corrected entire owner test binary must pass.
        log=(gate/'nextest-final.log').read_text(encoding='utf-8')
        failures=sorted(set(line.strip() for line in log.splitlines() if line.lstrip().startswith('FAIL [')))
        assert len(failures)==1 and 'native_fields_roots_loops_overwrite_and_release_match_both_modes' in failures[0]
        assert '2358 tests run: 2357 passed' in log and '1 failed' in log
        assert (gate/'owner-cache-corrected.exit').read_text().strip()=='0'

    OUT.mkdir(parents=True,exist_ok=False)
    paths=[Path(__file__).resolve(),*PINS.values(),*CASES.values()]
    # Include imported ECS input, not only its entry file.
    paths.append(CASES['ecs'].parent/'ecs.tn')
    hashes={str(p):sha(p) for p in paths};rows=[];summary=[]
    env={**os.environ,'TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_INCR_DIR':str(OUT/'cache')}
    for label,source in CASES.items():
        per={'old':[],'new':[]};ratios=[]
        for block in range(8):
            values={'old':[],'new':[]}
            for position,arm in enumerate(('old','new','new','old') if block%2==0 else ('new','old','old','new')):
                start=time.perf_counter_ns()
                result=subprocess.run([str(PINS[arm]),'check','--emit-llvm','--emit-mir',str(source)],capture_output=True,env={**env,"TN_EXPERIMENTAL_BOUNDS_CHECKS":str(int(arm=="new"))},timeout=120)
                elapsed=time.perf_counter_ns()-start
                assert result.returncode==0,(label,result.stderr[-1000:])
                prefix=f'{label}-b{block}-p{position}-{arm}';(OUT/(prefix+'.out')).write_bytes(result.stdout);(OUT/(prefix+'.err')).write_bytes(result.stderr)
                assert b"; ModuleID = 'typednative'" in result.stdout
                rows.append({'case':label,'block':block,'position':position,'arm':arm,'bounds_mode':int(arm=='new'),'ns':elapsed,'stdout_sha256':hashlib.sha256(result.stdout).hexdigest()});values[arm].append(elapsed);per[arm].append(elapsed)
            ratios.append(statistics.median(values['old'])/statistics.median(values['new']))
        old,new=map(statistics.median,(per['old'],per['new']))
        summary.append({'case':label,'old_ns':old,'new_ns':new,'ratio':old/new,'block_min':min(ratios),'block_max':max(ratios),'favorable':sum(x>1 for x in ratios)})
    assert all(sha(Path(p))==h for p,h in hashes.items())
    (OUT/'results.json').write_text(json.dumps({'hashes':hashes,'samples':rows,'summary':summary},indent=2),encoding='utf-8')
    print(summary)
