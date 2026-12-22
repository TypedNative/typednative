"""Owner-return stage 1. Baseline builds allowed; candidate and clocks require clearance."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import statistics
import subprocess

from prepare import HERE, ROOT, prepare

PIN = '3a7f6206914f999cc9c730c05c7fcdbe1d2c109bf389797fab8882939e79dce0'
SIZES = (0, 1, 17, 512, 4096)
POLICIES = ('direct_factory', 'fresh_fill', 'reuse_fill')
KEYS = {'ns', 'checksum', 'fields', 'allocs', 'frees'}


def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def command(cmd, log, env=None, expected=0):
    p = subprocess.run(list(map(str, cmd)), cwd=HERE, env=env, capture_output=True,
                       text=True, encoding='utf-8', errors='replace', timeout=600)
    log.write_text(p.stdout + p.stderr, encoding='utf-8')
    log.with_suffix(log.suffix + '.exit').write_text(str(p.returncode), encoding='utf-8')
    if p.returncode != expected:
        raise RuntimeError(f'exit {p.returncode}, expected {expected}: {log}')
    return p.stdout


def oracle(n, rounds):
    # Closed form, independently derived from row and metadata arithmetic series.
    return (68*n+19)*rounds*(rounds-1)//2 + rounds*(26*n*(n-1)+629*n+18)


def parse(text, n, rounds):
    lines = [s for s in text.splitlines() if s.startswith('ns=')]
    if len(lines) != 1:
        raise ValueError(text)
    pairs = [s.split('=') for s in lines[0].split()]
    if len(pairs) != len(KEYS) or {k for k, v in pairs} != KEYS:
        raise ValueError(text)
    row = {k: int(v) for k, v in pairs}
    if min(row.values()) < 0 or row['checksum'] != oracle(n, rounds) or row['fields'] != rounds*(4*n+2):
        raise ValueError(row)
    return row


def build(args):
    if args.label == 'candidate' and (not args.compiler_ready or not args.compiler_sha):
        raise SystemExit('Candidate hold: parent pin SHA and --compiler-ready required.')
    expected = PIN if args.label == 'baseline' else args.compiler_sha.lower()
    if sha(args.tn) != expected:
        raise SystemExit('Compiler pin mismatch.')
    if args.out.exists():
        raise SystemExit('Use a fresh output directory; evidence is never overwritten.')
    args.out.mkdir(parents=True)
    tn = args.out/'tn.exe'
    shutil.copyfile(args.tn, tn)
    if sha(tn) != expected or sha(args.tn) != expected:
        raise RuntimeError('Compiler changed during snapshot.')
    src = args.out/'source'; prepare(src)
    for p in sorted(HERE.glob('*.py')) + sorted(HERE.glob('*.c')) + sorted(HERE.glob('*.md')):
        shutil.copyfile(p, src/p.name)
    m = {'label': args.label, 'compiler_origin': str(args.tn), 'compiler_sha256': expected,
         'platform': platform.platform(), 'profile': 'generic LLVM O2, strict FP',
         'source_hashes': {p.name: sha(p) for p in sorted(src.iterdir())},
         'hashes': {str(p): sha(p) for p in [tn, *src.iterdir()]}, 'bins': {}}
    def track(*paths):
        for p in paths: m['hashes'][str(p)] = sha(p)
    command(['clang', '--version'], args.out/'clang-version.log')
    obj = args.out/'support.o'; obs = args.out/'observer.o'; osup = args.out/'observed-support.o'
    flags = ['clang', '-O2', '-Wall', '-Wextra', '-Werror', '-D_CRT_SECURE_NO_WARNINGS', '-c']
    command([*flags, src/'support.c', '-o', obj], args.out/'support-build.log')
    command([*flags, src/'observer.c', '-o', obs], args.out/'observer-build.log')
    command([*flags, '-DOR_OBSERVER', src/'support.c', '-o', osup], args.out/'observed-support-build.log')
    track(obj, obs, osup)
    for mode in ('gc', 'no_gc'):
        for counted in (False, True):
            tag = mode + ('_counted' if counted else '_stock')
            text = (src/'bench.tn').read_text(encoding='utf-8')
            if not counted:
                text = 'function no_count():u64{return 0;}\n' + text.replace('import core.mem;\n', '').replace('mem.alloc_count()', 'no_count()').replace('mem.free_count()', 'no_count()')
            fixture = args.out/(tag+'.tn'); fixture.write_text(text, encoding='utf-8')
            exe = args.out/(tag+'.exe'); runtime = args.out/(tag+'_runtime')
            env = {**os.environ, 'TN_INCR_DIR': str(args.out/'incremental'),
                   'TN_RUNTIME_CACHE_DIR': str(runtime)}
            cmd = [tn, 'build', '-O2', '--backend', 'llvm', '--emit-llvm', fixture, '--link', obj, '-o', exe]
            if mode == 'no_gc': cmd.append('--no-gc')
            ir = command(cmd, args.out/(tag+'-build.log'), env)
            ll = args.out/(tag+'.ll'); ll.write_text(ir, encoding='utf-8')
            if not counted and re.search(r'@tn_(alloc|free)_count\(', ir):
                raise RuntimeError('Counter instrumentation leaked into stock IR.')
            m['bins'][tag] = {'path': str(exe), 'mode': mode, 'counted': counted, 'observer': False}
            track(fixture, exe, ll)
            if not counted:
                objects = list(runtime.glob('*.o')) + list(runtime.glob('*.obj'))
                if len(objects) != 1: raise RuntimeError(f'Expected isolated runtime object: {objects}')
                rt = objects[0]; track(rt)
                hooked = ir
                for name, hook in {'tn_alloc': 'or_owner_alloc', 'tn_alloc_desc': 'or_owner_desc',
                                   'tn_dealloc': 'or_owner_free', 'tn_default_alloc': 'or_payload_alloc',
                                   'tn_default_alloc_atomic': 'or_payload_atomic',
                                   'tn_default_dealloc': 'or_payload_free'}.items():
                    hooked = re.sub('@'+name+r'\b', '@'+hook, hooked)
                oll = args.out/(mode+'_observed.ll'); oll.write_text(hooked, encoding='utf-8')
                oexe = args.out/(mode+'_observed.exe')
                command(['clang', '-O2', '-ffp-contract=off', '-fno-slp-vectorize', '-Wno-override-module',
                         oll, rt, obs, osup, '-o', oexe], args.out/(mode+'-observed-link.log'))
                m['bins'][mode+'_observed'] = {'path': str(oexe), 'mode': mode, 'counted': False, 'observer': True}
                track(oll, oexe)
        # Preserve named-return native control without executing the known-broken baseline.
        named = args.out/(mode+'_named.exe')
        cmd = [tn, 'build', '-O2', src/'named_control.tn', '--link', obj, '-o', named]
        if mode == 'no_gc': cmd.append('--no-gc')
        command(cmd, args.out/(mode+'-named-build.log'), env)
        track(named)
        # No emit: a fresh cache miss followed by a real hit on identical inputs.
        parity_env = {**env, 'TN_INCR_DIR': str(args.out/(mode+'_parity_cache')), 'TN_INCR_LOG': '1'}
        for state in ('clean', 'incremental'):
            pexe = args.out/(mode+'_'+state+'.exe')
            cmd = [tn, 'build', '-O2', args.out/(mode+'_stock.tn'), '--link', obj, '-o', pexe]
            if mode == 'no_gc': cmd.append('--no-gc')
            command(cmd, args.out/(mode+'-'+state+'-build.log'), parity_env)
            m['bins'][mode+'_'+state] = {'path': str(pexe), 'mode': mode, 'counted': False, 'observer': False}
            track(pexe)
        if 'incr: hit' not in (args.out/(mode+'-incremental-build.log')).read_text():
            raise RuntimeError('Incremental build did not report a cache hit.')
        print('Built '+mode, flush=True)
    for p, h in m['hashes'].items():
        if sha(p) != h: raise RuntimeError('Snapshot changed: '+p)
    (args.out/'manifest.json').write_text(json.dumps(m, indent=2), encoding='utf-8')


def load(out):
    m = json.loads((out/'manifest.json').read_text())
    for p, h in m['hashes'].items():
        if sha(p) != h: raise RuntimeError('Pinned artifact changed: '+p)
    return m


def execute(out, tag, info, n, rounds, policy, suffix, timing=False, mutate=False):
    env = {**os.environ, 'OR_N': str(n), 'OR_ROUNDS': str(rounds), 'OR_CASE': str(policy),
           'OR_TIMING': str(int(timing)), 'OR_MUTATE': str(int(mutate))}
    log = out/f'{tag}-p{policy}-n{n}-r{rounds}-{suffix}.log'
    if log.exists(): raise RuntimeError('Refusing to replace evidence: '+str(log))
    text = command([info['path']], log, env, 73 if mutate else 0)
    if mutate:
        if 'field mismatch' not in log.read_text(): raise RuntimeError('Wrong negative-control failure.')
        return None
    row = parse(text, n, rounds)
    if not timing and row['ns']: raise RuntimeError('Clock hold violated.')
    if info['counted'] and info['mode'] == 'no_gc' and row['allocs'] != row['frees']:
        raise RuntimeError('No-GC lifecycle imbalance: '+str(row))
    if info['observer']:
        for key in ('domain', 'hist'):
            row[key] = [{k: int(v) for k, v in (s.split('=') for s in line.split()[1:])}
                        for line in text.splitlines() if line.startswith(key+' ')]
        for d in row['domain']:
            hist = [h for h in row['hist'] if h['kind'] == d['kind']]
            if sum(h['count'] for h in hist) != d['allocs'] or sum(h['size']*h['count'] for h in hist) != d['bytes']:
                raise RuntimeError('Histogram/count mismatch.')
            if info['mode'] == 'no_gc' and d['allocs'] != d['releases']:
                raise RuntimeError('Observed release-request imbalance.')
    return row


def verify(args):
    m = load(args.out); target = args.out/'verification.json'
    if target.exists(): raise SystemExit('Verification already recorded.')
    records = []; counts = {}
    for tag, info in m['bins'].items():
        for policy in range(3):
            for n in SIZES:
                row = execute(args.out, tag, info, n, 3, policy, 'verify')
                records.append({'tag': tag, 'policy': policy, 'n': n, 'rounds': 3, **row})
                counts[tag, policy, n] = row
            execute(args.out, tag, info, 17, 2, policy, 'negative', mutate=True)
    for mode in ('gc', 'no_gc'):
        for policy in range(3):
            for n in SIZES:
                observed = counts[mode+'_observed', policy, n]
                counted = counts[mode+'_counted', policy, n]
                if sum(d['allocs'] for d in observed['domain']) != counted['allocs']:
                    raise RuntimeError('Runtime counters/observer routes disagree.')
                if mode == 'no_gc' and sum(d['releases'] for d in observed['domain']) != counted['frees']:
                    raise RuntimeError('No-GC release requests/runtime frees disagree.')
                for state in ('stock', 'clean', 'incremental'):
                    row = counts[mode+'_'+state, policy, n]
                    if row['checksum'] != counted['checksum'] or row['fields'] != counted['fields']:
                        raise RuntimeError('Clean/cache parity failed.')
    load(args.out)
    target.write_text(json.dumps({'manifest_sha256': sha(args.out/'manifest.json'), 'records': records,
                                  'negative_controls': len(m['bins'])*3, 'clocks_enabled': False,
                                  'named_control': 'built, not executed: baseline named-return bug'}, indent=2))
    print(f'Verified {len(records)} cases, {len(m["bins"])*3} negative controls; clocks disabled.', flush=True)


def measure(args):
    if not args.timings_cleared: raise SystemExit('Timing hold: parent CPU-quiet clearance required.')
    baseline = load(args.out); candidate = load(args.candidate_dir)
    if baseline['label'] != 'baseline' or candidate['label'] != 'candidate': raise RuntimeError('Wrong labels.')
    for key in ('bench.tn', 'support.c', 'observer.c', 'prepare.py', 'run.py'):
        if baseline['source_hashes'][key] != candidate['source_hashes'][key]: raise RuntimeError('Unmatched sources: '+key)
    for out in (args.out, args.candidate_dir):
        proof = json.loads((out/'verification.json').read_text())
        if proof['manifest_sha256'] != sha(out/'manifest.json'): raise RuntimeError('Stale verification.')
    target = args.out/'samples.jsonl'; summary = []
    with target.open('x', encoding='utf-8') as stream:
        for mode in ('gc', 'no_gc'):
            tag = mode+'_stock'
            for policy in range(3):
                for n in SIZES:
                    samples = {'A': [], 'B': []}
                    for block in range(args.blocks):
                        for slot, arm in enumerate('ABBA'):
                            out, m = (args.out, baseline) if arm == 'A' else (args.candidate_dir, candidate)
                            row = execute(out, tag, m['bins'][tag], n, args.rounds, policy,
                                          f'b{block}-s{slot}', timing=True)
                            if not row['ns']: raise RuntimeError('Zero timing duration.')
                            stream.write(json.dumps({'mode': mode, 'policy': policy, 'n': n, 'rounds': args.rounds,
                                                     'block': block, 'slot': slot, 'arm': arm, **row})+'\n')
                            stream.flush(); samples[arm].append(row['ns'])
                    a, b = (statistics.median(samples[x]) for x in 'AB')
                    summary.append({'mode': mode, 'policy': policy, 'n': n, 'samples_per_arm': 2*args.blocks,
                                    'baseline_ns': a, 'candidate_ns': b, 'baseline_over_candidate': a/b})
    load(args.out); load(args.candidate_dir)
    (args.out/'summary.json').write_text(json.dumps(summary, indent=2))


def self_test():
    for n in SIZES:
        for rounds in (1, 3, 17):
            expected = sum(sum(frame*17+i*13+j*101 for i in range(n) for j in range(4))
                           + frame*19+7+n*23+11 for frame in range(rounds))
            assert oracle(n, rounds) == expected
            parse(f'ns=0 checksum={expected} fields={rounds*(4*n+2)} allocs=0 frees=0', n, rounds)
    try: parse('ns=0 checksum=0 fields=6 allocs=0 frees=0', 1, 1)
    except ValueError: pass
    else: raise AssertionError('Wrong checksum accepted.')
    assert sum((0, 101, 202, 303)) == sum((101, 0, 202, 303))
    print('Oracle and strict-parser self-test passed. No builds or clocks.')


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('stage', choices=('prepare', 'self-test', 'build', 'verify', 'measure'))
    p.add_argument('--out', type=Path, default=HERE/'target'/'baseline_v2')
    p.add_argument('--tn', type=Path, default=ROOT/'reports/ecs-owner-returns/tn-baseline.exe')
    p.add_argument('--label', choices=('baseline', 'candidate'), default='baseline')
    p.add_argument('--compiler-sha')
    p.add_argument('--compiler-ready', action='store_true')
    p.add_argument('--timings-cleared', action='store_true')
    p.add_argument('--candidate-dir', type=Path, default=HERE/'target'/'candidate_v2')
    p.add_argument('--rounds', type=int, default=128)
    p.add_argument('--blocks', type=int, default=16)
    args = p.parse_args()
    args.out = args.out.resolve(); args.tn = args.tn.resolve(); args.candidate_dir = args.candidate_dir.resolve()
    if not 1 <= args.rounds <= 65536 or not 1 <= args.blocks <= 64: p.error('Invalid rounds/blocks.')
    if args.stage == 'prepare': prepare()
    elif args.stage == 'self-test': self_test()
    else: {'build': build, 'verify': verify, 'measure': measure}[args.stage](args)
