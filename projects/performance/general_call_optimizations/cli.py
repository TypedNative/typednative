"""Balanced general compiler cost; invoke only after native timings and test gates."""
from pathlib import Path
import argparse, importlib.util, json, os, statistics, subprocess, time

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('general', HERE / 'run.py')
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)


def prepare(out):
    out.mkdir(parents=True, exist_ok=False)
    m = {'hashes': {str(p): bench.sha(p) for p in
                   (Path(__file__), HERE / 'run.py', bench.OLD, bench.NEW)}, 'cases': {}}
    control = 'function sum(read n:usize):usize{let i:usize=0;let s:usize=0;while(i<n){s=s+i;i=i+1;}return s;}function main():void{println(sum(100));}'
    chain = ''.join(f'function h{i}(read x:f32):f32{{return ' +
                    (f'h{i+1}(x)' if i < 63 else 'x*0.5+0.125') + ';}' for i in range(64))
    chain += 'function kernel(write d:Slice<f32>,read s:Slice<f32>,read n:usize):void{let i:usize=0;while(i<n){d[i]=h0(s[i]);i=i+1;}}function main():void{}'
    cases = [('control', control, '0', '0', True),
             ('views', bench.source('f64', 'views'), '1', '0', False),
             ('static', bench.source('f32', 'static'), '0', '0', False),
             ('dynamic_off', bench.source('f64', 'dynamic'), '0', '0', True),
             ('dynamic_on', bench.source('f64', 'dynamic'), '0', '1', False),
             ('chain64', chain, '0', '1', True)]
    for key, text, bounds, dynamic, identical in cases:
        src = out / (key + '.tn')
        src.write_text(text, encoding='utf-8')
        m['hashes'][str(src)] = bench.sha(src)
        m['cases'][key] = dict(source=str(src), bounds=bounds, dynamic=dynamic, identical=identical)
    (out / 'manifest.json').write_text(json.dumps(m, indent=2), encoding='utf-8')
    print('prepared', len(cases), 'CLI cases', flush=True)


def invoke(out, key, c, arm, tag):
    env = {**os.environ, 'TN_EXPERIMENTAL_BOUNDS_CHECKS': c['bounds'],
           'TN_EXPERIMENTAL_DYNAMIC_LOOPS': c['dynamic'],
           'TN_EXPERIMENTAL_OWNER_SLOTS': '0', 'TN_INCR_DIR': str(out / ('cache-' + arm))}
    start = time.perf_counter_ns()
    p = subprocess.run([str(bench.OLD if arm == 'old' else bench.NEW), 'check', '-O2',
                        '--emit-mir', '--emit-llvm', c['source']], env=env,
                       capture_output=True, timeout=180)
    ns = time.perf_counter_ns() - start
    stdout, stderr = out / (tag + '.out'), out / (tag + '.err')
    stdout.write_bytes(p.stdout)
    stderr.write_bytes(p.stderr)
    assert p.returncode == 0, (key, arm, p.stderr[-1200:])
    assert b'; ModuleID' in p.stdout
    return dict(case=key, arm=arm, ns=ns, code=p.returncode, stdout=str(stdout),
                stdout_sha256=bench.sha(stdout), stderr=str(stderr), stderr_sha256=bench.sha(stderr))


def measure(out):
    m = json.loads((out / 'manifest.json').read_text(encoding='utf-8'))
    assert all(bench.sha(p) == h for p, h in m['hashes'].items())
    rows, summaries, warmups = [], [], []
    assert not (out / 'samples.json').exists()
    for key, c in m['cases'].items():
        for arm in ('old', 'new'):
            warmups.append(invoke(out, key, c, arm, key + '-warm-' + arm))
        for block in range(8):
            for position, arm in enumerate(('old', 'new', 'new', 'old') if block % 2 == 0 else ('new', 'old', 'old', 'new')):
                r = invoke(out, key, c, arm, f'{key}-b{block}-p{position}')
                r.update(block=block, position=position)
                rows.append(r)
        rr = [r for r in rows if r['case'] == key]
        med = {a: statistics.median(r['ns'] for r in rr if r['arm'] == a) for a in ('old', 'new')}
        if c['identical']:
            def module(r):
                data = Path(r['stdout']).read_bytes().replace(b'\r\n', b'\n')
                return data[data.index(b'; ModuleID'):]
            assert len({module(r) for r in rr}) == 1, key
        summaries.append(dict(case=key, old_ns=med['old'], new_ns=med['new'], ratio=med['old'] / med['new']))
        print(key, summaries[-1], flush=True)
        for name, value in [('samples', rows), ('summary', summaries), ('warmups', warmups)]:
            (out / (name + '.json')).write_text(json.dumps(value, indent=2), encoding='utf-8')
    assert all(bench.sha(p) == h for p, h in m['hashes'].items())
    print('PASS', len(rows), 'CLI observations', len(warmups), 'warmups', flush=True)


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('action', choices=['prepare', 'measure'])
    p.add_argument('out', type=Path)
    a = p.parse_args()
    globals()[a.action](a.out.resolve())
