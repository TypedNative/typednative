#!/usr/bin/env python3
"""Dependency-free build, independent validation and interleaved comparison."""
import argparse
from dataclasses import asdict, dataclass, replace
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import statistics
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
from generate_tn import generate


@dataclass(frozen=True)
class Case:
    name: str
    kind: int
    n: int
    rounds: int
    width: int = 1
    hint: int = 0


def cases():
    out = []
    for n in (1000, 1000000, 10000000):
        for kind, label in enumerate(('sum_index', 'sum_slice', 'update_index', 'update_slice', 'filter'), 1):
            out.append(Case(f'array_{label}_{n}', kind, n, max(3, 3000000 // n)))
    for w in (2, 8, 32, 128):
        for kind, label in ((6, 'direct'), (7, 'optional'), (8, 'result')):
            out.append(Case(f'struct_{w*8}_{label}', kind, 10000, 20, w))
    for w in (1, 8):
        for kind, label in ((9, 'none'), (10, 'exact'), (11, 'small')):
            out.append(Case(f'growth_{w*8}_{label}', kind, 20000, 8, w))
    out += [Case('alloc_small', 12, 2000, 15, 4), Case('alloc_large', 12, 128, 15, 1024),
            Case('parse_checksum', 13, 20000, 15), Case('parse_records', 14, 20000, 15),
            Case('i4_factory', 15, 4096, 100), Case('i4_caller_storage', 16, 4096, 100)]
    out += [Case(f'graph_survive_{h}', 17, 2000, 20, 16, h) for h in (0, 50, 100)]
    for h in (0, 1):
        for kind, label in ((18, 'insert'), (19, 'query'), (20, 'update'), (21, 'churn')):
            out.append(Case(f'ecs_{label}_reserve_{h}', kind, 20000, 30 if kind in (19, 20) else 10, hint=h))
    return out


def sequence_sum(n):
    cycles, tail = divmod(n, 251)
    return cycles * (250 * 251 // 2) + tail * (tail - 1) // 2


def oracle(c):
    n, r, w, k = c.n, c.rounds, c.width, c.kind
    base = sequence_sum(n)
    if k in (1, 2): return base * r
    if k in (3, 4): return base + n * r
    if k == 5:
        q, rem = divmod(n, 251)
        return (q * sum(range(0, 251, 2)) + sum(x for x in range(rem) if x % 2 == 0)) * r
    if k in (6, 7, 8):
        # Rotate each column independently, unlike the benchmark's row loops.
        return sum(sequence_sum(n+j)-sequence_sum(j) for j in range(w)) + n*r
    if k in (9, 10, 11, 12): return base * w * r
    if k in (13, 14): return n * (123+456+789) * r
    if k in (15, 16): return base * r
    if k == 17: return sum(i % 251 for i in range(n) if i % 100 < c.hint) * (w+1) * r
    count = (n + 1) // 2
    if k == 18: return 3*n*(n-1)//2 * r
    if k == 19: return (3*count*(count-1) + 7*count) * r
    if k == 20: return 3*n*(n-1)//2 + 7*count*r
    if k == 21: return (3*n*(n-1)//2 + 7*count) * r
    raise ValueError(c)


def parse(output):
    rows = [line for line in output.splitlines() if line.startswith('checksum=')]
    if len(rows) != 1:
        raise ValueError(f'expected exactly one result: {output!r}')
    row = dict(token.split('=') for token in rows[0].split())
    if set(row) != {'checksum', 'ns', 'allocs', 'frees', 'rss'}:
        raise ValueError(row)
    result = {k: int(v) for k, v in row.items()}
    if any(x < 0 for x in result.values()): raise ValueError(result)
    result['cycles_ns'] = [int(line.split('=')[1]) for line in output.splitlines() if line.startswith('cycle_ns=')]
    return result


def validate(c, result):
    if result['checksum'] != oracle(c):
        raise AssertionError(f'{c.name}: expected {oracle(c)}, got {result}')
    if c.kind == 17 and len(result['cycles_ns']) != c.rounds:
        raise AssertionError('missing graph cycle timings')


def self_test():
    assert sequence_sum(252) == sum(i % 251 for i in range(252))
    for c in cases():
        for n in (0, 1, 17, 251, 253):
            x = replace(c, n=n, rounds=3)
            assert 0 <= oracle(x) < 2**64
    c = Case('negative', 1, 17, 3)
    result = parse(f'checksum={oracle(c)} ns=1 allocs=0 frees=0 rss=1')
    validate(c, result)
    try:
        validate(c, {**result, 'checksum': result['checksum']+1})
    except AssertionError:
        pass
    else:
        raise AssertionError('wrong checksum was accepted')
    print('self-test: independent oracle, strict result parser, wrong-result control passed', flush=True)


def command(cmd, log=None, env=None, timeout=180):
    p = subprocess.run([str(x) for x in cmd], cwd=HERE, env=env, capture_output=True,
                       text=True, encoding='utf-8', errors='replace', timeout=timeout)
    if log: Path(log).write_text(p.stdout+p.stderr, encoding='utf-8')
    if p.returncode:
        raise RuntimeError(f'exit {p.returncode}: {cmd}\n{p.stdout}\n{p.stderr}')
    return p.stdout


def build(args, out):
    generate()
    obj = out / ('support.obj' if os.name == 'nt' else 'support.o')
    command(['clang', '-O2', '-D_CRT_SECURE_NO_WARNINGS', '-c', HERE/'support.c', '-o', obj], out/'support-build.log')
    suffix = '.exe' if os.name == 'nt' else ''
    bins = {}
    for opt, counted in ((0,False),(2,False),(2,True)):
        for language in ('c', 'rust', 'tn_gc', 'tn_no_gc', 'tn_graph'):
            tag=f'{language}-O{opt}'+('-counted' if counted else '')
            exe = out / f'{tag}{suffix}'
            native=args.profile=='native' and opt==2
            native_opt=3 if native else opt
            if language == 'c':
                cmd = ['clang', '-std=c11', f'-O{native_opt}', '-D_CRT_SECURE_NO_WARNINGS', HERE/'bench.c', obj, '-o', exe]
                if counted:cmd.append('-DPERF_COUNTERS')
                if native:cmd.append('-march=native')
            elif language == 'rust':
                cmd = ['rustc', '--edition=2021', '-C', f'opt-level={native_opt}', '-C', 'overflow-checks=yes',
                       '-C', 'codegen-units=1', '-C', f'link-arg={obj}', HERE/'bench.rs', '-o', exe]
                if counted:cmd+=['--cfg','perf_counters']
                if native:cmd+=['-C','target-cpu=native']
            else:
                src = 'graph.tn' if language == 'tn_graph' else 'bench.tn'
                source=HERE/src
                if not counted:
                    source=out/('stock_'+src)
                    source.write_text('function stock_count():u64 {return 0;}\n'+(HERE/src).read_text(encoding='utf-8').replace('mem.alloc_count()','stock_count()').replace('mem.free_count()','stock_count()'),encoding='utf-8')
                cmd = [args.tn, 'build', f'-O{opt}', '--backend', 'llvm', source, '--link', obj, '-o', exe]
                if language == 'tn_no_gc': cmd.append('--no-gc')
                if native:cmd+=['--target-cpu','native']
            command(cmd, out/f'{tag}-build.log')
            bins[tag] = str(exe)
            print(f'built {tag}', flush=True)
    # Verify the expected no-GC restriction instead of silently omitting graph.
    p = subprocess.run([str(args.tn), 'check', '--no-gc', str(HERE/'graph.tn')], capture_output=True, text=True)
    (out/'graph-no-gc-rejection.log').write_text(p.stdout+p.stderr, encoding='utf-8')
    assert p.returncode != 0 and 'E2004' in p.stdout+p.stderr
    return bins


def environment(c):
    env = os.environ.copy()
    for key, value in {'CASE':c.kind, 'N':c.n, 'ROUNDS':c.rounds, 'WIDTH':c.width, 'HINT':c.hint}.items():
        env['PERF_'+key] = str(value)
    return env


def execute(exe, c):
    start = time.perf_counter_ns()
    try:
        output = command([exe], env=environment(c))
    except Exception as error:
        raise RuntimeError(f'{c.name} (kind={c.kind}, n={c.n}, rounds={c.rounds}, width={c.width}, hint={c.hint}): {error}') from error
    result = parse(output)
    result['process_ns'] = time.perf_counter_ns()-start
    result['stdout'] = output
    validate(c, result)
    return result


def variants(c, opt):
    return [f'{x}-O{opt}' for x in (('c', 'rust', 'tn_graph') if c.kind == 17 else ('c', 'rust', 'tn_gc', 'tn_no_gc'))]


def verify(bins, selected, out):
    records = []
    # Unique kind/width/hint patterns; original N does not change boundary coverage.
    patterns = {(c.kind,c.width,c.hint):c for c in selected}
    for opt in (0, 2):
        for c in patterns.values():
            for n in (0, 1, 17):
                check = replace(c, n=n, rounds=3)
                for v in variants(c, opt):
                    result = execute(bins[v], check)
                    records.append({'case':asdict(check),'variant':v,'checksum':result['checksum']})
            # The independently instrumented binaries must have identical results.
            if opt==2:
                check=replace(c,n=17,rounds=3)
                for v in variants(c,2):
                    result=execute(bins[v+'-counted'],check)
                    records.append({'case':asdict(check),'variant':v+'-counted','checksum':result['checksum']})
        for kind in (13,14):
            for v in variants(Case('',kind,1,1),opt):
                bad = Case('malformed',kind,1,1,hint=1)
                p = subprocess.run([bins[v]], cwd=HERE, env=environment(bad), capture_output=True)
                assert p.returncode != 0, f'{v} accepted malformed parser input'
    (out/'verification.json').write_text(json.dumps({'checks':records,'malformed_rejections':16,'wrong_result_control':True},indent=2))
    print(f'verified {len(records)} cross-language boundary executions + 16 malformed-input rejections',flush=True)


def percentile(values, q):
    return sorted(values)[max(0, math.ceil(len(values)*q)-1)]


def summarize(samples):
    times = [x['ns']/1e6 for x in samples]
    cycles = [t/1e6 for x in samples for t in x['cycles_ns']]
    return {'median_ms':statistics.median(times),'p95_ms':percentile(times,.95),
            'min_ms':min(times),'max_ms':max(times),
            'median_allocs':statistics.median(x['allocs'] for x in samples),
            'median_frees':statistics.median(x['frees'] for x in samples),
            'median_rss_mib':statistics.median(x['rss'] for x in samples)/1048576,
            'cycle_p95_ms':percentile(cycles,.95) if cycles else None}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tn', type=Path, default=ROOT/'reports/ecs-implementation/tn-final.exe')
    parser.add_argument('--out', type=Path, default=HERE/'target/results')
    parser.add_argument('--repeat', type=int, default=21)
    parser.add_argument('--warmups', type=int, default=2)
    parser.add_argument('--cases', help='comma-separated exact names')
    parser.add_argument('--quick', action='store_true', help='bounded smoke workload; not production-sized performance')
    parser.add_argument('--profile', choices=('generic','native'), default='generic',
                        help='generic: equal O2; native: C/Rust O3 and TN maximum O2, native CPU, no LTO')
    parser.add_argument('--skip-build', action='store_true')
    parser.add_argument('--verify-only', action='store_true')
    parser.add_argument('--self-test', action='store_true')
    parser.add_argument('--list', action='store_true')
    args=parser.parse_args()
    self_test()
    if args.self_test:return
    selected=cases()
    if args.list:
        print('\n'.join(c.name for c in selected));return
    if args.cases:
        names=set(args.cases.split(','));selected=[c for c in selected if c.name in names]
        if names != {c.name for c in selected}:parser.error('unknown case name')
    if args.repeat<1 or args.warmups<0:parser.error('invalid repeat/warmups')
    if args.quick:selected=[replace(c,n=min(c.n,1000),rounds=3) for c in selected]
    out=args.out.resolve();out.mkdir(parents=True,exist_ok=True);args.tn=args.tn.resolve()
    manifest=out/'binaries.json'
    if args.skip_build:
        build_record=json.loads(manifest.read_text())
        assert build_record['sources']==source_hashes() and build_record['profile']==args.profile, 'sources/profile changed; rebuild required'
        assert build_record['tn_sha256']==hashlib.sha256(args.tn.read_bytes()).hexdigest(), 'compiler changed; rebuild required'
        bins=build_record['binaries']
    else:
        bins=build(args,out);manifest.write_text(json.dumps({'binaries':bins,'sources':source_hashes(),'profile':args.profile,
                  'tn_sha256':hashlib.sha256(args.tn.read_bytes()).hexdigest()},indent=2))
    verify(bins,selected,out)
    if args.verify_only:return
    data={'method':{'repeat':args.repeat,'warmups':args.warmups,'quick':args.quick,
           'platform':platform.platform(),'python':sys.version,'cpu':platform.processor(),
           'clang':command(['clang','--version']),'rustc':command(['rustc','-vV']),
           'tn_sha256':hashlib.sha256(args.tn.read_bytes()).hexdigest(),
           'source_hashes':{p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in HERE.iterdir() if p.suffix in ('.c','.rs','.tn','.py')},
           'profile':args.profile,
           'flags':('O2 generic CPU' if args.profile=='generic' else 'C/Rust O3, TN maximum O2, native CPU')+'; no LTO; Rust overflow checks enabled; C checked payload additions/multiplications; inputs bounded',
           'note':'Stock timings without allocation counters; separate counted diagnostics after timing. Fresh interleaved processes; no overlapping builds. Cycle latency is not a GC pause.'},'cases':{}}
    rng=random.Random(20261125)
    for c in selected:
        rows={v:[] for v in variants(c,2)}
        for i in range(args.repeat+args.warmups):
            order=list(rows);rng.shuffle(order)
            for v in order:
                result=execute(bins[v],c)
                if i>=args.warmups:rows[v].append(result)
        data['cases'][c.name]={'config':asdict(c),'samples':rows,'summary':{v:summarize(a) for v,a in rows.items()}}
        (out/'results.json').write_text(json.dumps(data,indent=2),encoding='utf-8')
        print(c.name, {v:round(summarize(a)['median_ms'],3) for v,a in rows.items()},flush=True)
    for c in selected:
        row=data['cases'][c.name]
        row['allocation_diagnostics']={v:[execute(bins[v+'-counted'],c) for _ in range(3)] for v in variants(c,2)}
    (out/'results.json').write_text(json.dumps(data,indent=2),encoding='utf-8')
    lines=['# Performance results','','Median milliseconds; see README for interpretation.','',
           '| Case | C | Rust | TN GC | TN no-GC |','|---|---:|---:|---:|---:|']
    for name,row in data['cases'].items():
        q=row['summary'];lines.append('| '+name+' | '+' | '.join(f"{q[v]['median_ms']:.3f}" if v in q else 'unsupported' for v in ['c-O2','rust-O2','tn_graph-O2' if row['config']['kind']==17 else 'tn_gc-O2','tn_no_gc-O2'])+' |')
    (out/'RESULTS.md').write_text('\n'.join(lines)+'\n',encoding='utf-8')
    print(f'DONE: {len(selected)} cases; raw samples and checks in {out}',flush=True)


def source_hashes():
    return {p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in HERE.iterdir()
            if p.suffix in ('.c','.rs','.tn','.py')}


if __name__=='__main__':main()
