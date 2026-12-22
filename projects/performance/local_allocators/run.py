"""Serial, dependency-free harness. Build readiness and timing clearance are explicit."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile

from prepare import HERE, POLICIES, prepare

ROOT = HERE.parents[2]
KEYS = set('ns allocs frees ctor_ns ctor_allocs total_allocs total_frees checksum used reserved live retained'.split())


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def oracle(n, rounds):
    # Sum columns and arithmetic series; independent of the C oracle's row loop.
    return 68 * n * rounds * (rounds - 1) // 2 + 52 * rounds * n * (n - 1) // 2 + 606 * n * rounds


def parse(text, n, rounds):
    lines = [line for line in text.splitlines() if line.startswith('ns=')]
    if len(lines) != 1:
        raise ValueError(text)
    items = [token.split('=') for token in lines[0].split()]
    if len(items) != len(KEYS) or {k for k, _ in items} != KEYS:
        raise ValueError(text)
    result = {k: int(v) for k, v in items}
    if min(result.values()) < 0 or result['checksum'] != oracle(n, rounds):
        raise ValueError(result)
    return result


def command(cmd, log, env=None, expected=0):
    p = subprocess.run([str(x) for x in cmd], cwd=HERE, env=env,
                       capture_output=True, text=True, timeout=600)
    log.write_text(p.stdout + p.stderr, encoding='utf-8')
    log.with_suffix(log.suffix + '.exit').write_text(str(p.returncode), encoding='utf-8')
    if p.returncode != expected:
        raise RuntimeError(f'exit {p.returncode}, expected {expected}: {cmd}; see {log}')
    return p.stdout + p.stderr


def build(args):
    if not args.compiler_ready:
        raise SystemExit('Build hold: pass --compiler-ready only after parent readiness notification.')
    if args.out.exists():
        raise SystemExit('Use a fresh output directory; raw evidence is never overwritten.')
    for compiler in (args.baseline, args.candidate):
        if not compiler.is_file():
            raise SystemExit(f'Missing pinned compiler: {compiler}')
    args.out.mkdir(parents=True)
    origins = {}
    # The development executable may change while parent gates run. Compile only
    # with our protected snapshots, and record the exact bytes actually used.
    for label in ('baseline', 'candidate'):
        origin = getattr(args, label)
        before = sha(origin)
        snapshot = args.out / f'tn-{label}.exe'
        shutil.copyfile(origin, snapshot)
        if sha(snapshot) != before or sha(origin) != before:
            raise RuntimeError(f'Compiler changed while pinning: {origin}')
        origins[label] = {'path': str(origin), 'sha256': before}
        setattr(args, label, snapshot)
    prepare()
    sources = sorted(HERE.glob('*.tn')) + sorted(HERE.glob('*.py')) + [HERE / 'support.c']
    tracked = sources + [args.baseline, args.candidate]
    hashes = {str(p.resolve()): sha(p) for p in tracked}
    manifest = {'hashes': hashes, 'bins': {}, 'platform': platform.platform(),
                'profile': 'generic O2 LLVM', 'modes': ['no_gc', 'gc'] if args.gc else ['no_gc'],
                'baseline': str(args.baseline), 'candidate': str(args.candidate), 'origins': origins}
    obj = args.out / 'support.o'
    command(['clang', '--version'], args.out / 'clang-version.log')
    command(['clang', '-O2', '-Wall', '-Wextra', '-Werror', '-D_CRT_SECURE_NO_WARNINGS',
             '-c', HERE / 'support.c', '-o', obj], args.out / 'support-build.log')
    manifest['hashes'][str(obj)] = sha(obj)
    for label, compiler in (('baseline', args.baseline), ('candidate', args.candidate)):
        for policy in (POLICIES[:2] if label == 'baseline' else POLICIES):
            for mode in manifest['modes']:
                for counted in (False, True):
                    tag = f'{label}-{policy}-{mode}-' + ('counted' if counted else 'stock')
                    text = (HERE / f'{policy}.tn').read_text(encoding='utf-8')
                    if not counted:
                        text = ('function stock_count():u64 {return 0;}\n' +
                                text.replace('mem.alloc_count()', 'stock_count()')
                                .replace('mem.free_count()', 'stock_count()'))
                    src = args.out / (tag.replace('-', '_') + '.tn')
                    src.write_text(text, encoding='utf-8')
                    exe = args.out / (tag + ('.exe' if os.name == 'nt' else ''))
                    cmd = [compiler, 'build', '-O2', '--backend', 'llvm', src, '--link', obj, '-o', exe]
                    if mode == 'no_gc':
                        cmd.append('--no-gc')
                    env = {**os.environ, 'TN_RUNTIME_CACHE_DIR': str(args.out / f'runtime-{label}')}
                    command(cmd, args.out / f'{tag}-build.log', env)
                    manifest['bins'][tag] = {'path': str(exe), 'policy': policy, 'mode': mode,
                                             'counted': counted, 'compiler': label}
                    for p in (src, exe):
                        manifest['hashes'][str(p)] = sha(p)
                    print(f'Built {tag}', flush=True)
    for path, digest in hashes.items():
        if sha(path) != digest:
            raise RuntimeError(f'Input changed during serial build: {path}')
    (args.out / 'manifest.json').write_text(json.dumps(manifest, indent=2), encoding='utf-8')


def load(out):
    manifest = json.loads((out / 'manifest.json').read_text(encoding='utf-8'))
    for path, digest in manifest['hashes'].items():
        if sha(path) != digest:
            raise RuntimeError(f'Pinned input or binary changed: {path}')
    return manifest


def execute(out, tag, info, n, rounds, timing=False, mutate=False, suffix=''):
    env = {**os.environ, 'LA_N': str(n), 'LA_ROUNDS': str(rounds),
           'LA_TIMING': str(int(timing)), 'LA_MUTATE': str(int(mutate))}
    log = out / f'{tag}-n{n}-r{rounds}{suffix}.log'
    text = command([info['path']], log, env, expected=73 if mutate else 0)
    if mutate:
        if 'field mismatch' not in text:
            raise RuntimeError('Negative control failed without the expected field diagnostic')
        return None
    row = parse(text, n, rounds)
    if info['counted'] and info['mode'] == 'no_gc' and row['total_allocs'] != row['total_frees']:
        raise RuntimeError(f'Unbalanced no-GC lifecycle: {tag}: {row}')
    if not timing and (row['ns'] or row['ctor_ns']):
        raise RuntimeError('Clock active during non-timing verification')
    if info['policy'] in POLICIES[2:]:
        if row['live'] != 1 or row['used'] < n * 32 or row['reserved'] < row['used']:
            raise RuntimeError(f'Invalid live allocation statistics: {row}')
        if info['policy'] == 'arena_cold' and row['retained'] != 0:
            raise RuntimeError(row)
        if info['policy'] == 'arena_warm' and not 0 < row['retained'] <= 131136:
            raise RuntimeError(row)
    return row


def verify(args):
    manifest = load(args.out)
    proof = args.out / 'verification.json'
    if proof.exists():
        raise SystemExit('Verification already recorded; use a new build for a new verification.')
    records = []
    for tag, info in manifest['bins'].items():
        for n in (1, 31, 32, 513, 4096):
            row = execute(args.out, tag, info, n, 3, suffix='-verify')
            records.append({'tag': tag, 'n': n, 'rounds': 3, **row})
        execute(args.out, tag, info, 17, 2, mutate=True, suffix='-mutation')
    load(args.out)
    proof.write_text(json.dumps({'manifest_sha256': sha(args.out / 'manifest.json'),
                                'records': records, 'sum_preserving_controls': len(manifest['bins'])},
                               indent=2), encoding='utf-8')
    print(f'Verified {len(records)} executions; clocks disabled; field mutation rejected for every binary.')


def measure(args):
    if not args.timings_cleared:
        raise SystemExit('Timing hold: parent must explicitly clear serial measurement before --timings-cleared.')
    manifest = load(args.out)
    proof = json.loads((args.out / 'verification.json').read_text(encoding='utf-8'))
    if proof['manifest_sha256'] != sha(args.out / 'manifest.json'):
        raise RuntimeError('Verification belongs to another manifest')
    raw = args.out / 'samples.jsonl'
    if raw.exists():
        raise SystemExit('Samples already exist; preserve evidence and use a fresh build directory.')
    comparisons = [('growth_old_new', 'baseline-system_growth', 'candidate-system_growth'),
                   ('exact_old_new', 'baseline-system_exact', 'candidate-system_exact')]
    comparisons += [(p, 'candidate-system_exact', f'candidate-{p}') for p in POLICIES[2:]]
    summary = []
    # Sixteen serial ABBA blocks (32 observations per arm), never parallel jobs.
    with raw.open('x', encoding='utf-8') as stream:
        for mode in manifest['modes']:
            for n in (32, 512, 4096):
                for name, a, b in comparisons:
                    rows = {'A': [], 'B': []}
                    for block in range(16):
                        for slot, arm in enumerate('ABBA'):
                            tag = f'{a if arm == "A" else b}-{mode}-stock'
                            row = execute(args.out, tag, manifest['bins'][tag], n, args.rounds, True,
                                          suffix=f'-{name}-b{block}-s{slot}')
                            if not row['ns']:
                                raise RuntimeError('Zero duration cannot be used as a timing sample')
                            record = {'pair': name, 'arm': arm, 'mode': mode, 'n': n,
                                      'rounds': args.rounds, 'block': block, 'slot': slot, 'tag': tag, **row}
                            stream.write(json.dumps(record) + '\n'); stream.flush()
                            rows[arm].append(row['ns'])
                    ma, mb = (statistics.median(rows[arm]) for arm in 'AB')
                    summary.append({'pair': name, 'mode': mode, 'n': n, 'samples_per_arm': 32,
                                    'median_A_ns': ma, 'median_B_ns': mb, 'A_over_B': ma / mb})
                    print(f'Finished {mode} n={n} {name}', flush=True)
    # Separate diagnostic executions after ALL stock timing. Never combine their ns with timings.
    counters = []
    for tag, info in manifest['bins'].items():
        if info['counted']:
            for n in (32, 512, 4096):
                row = execute(args.out, tag, info, n, args.rounds, suffix='-counters')
                counters.append({'tag': tag, 'n': n, 'rounds': args.rounds, **row})
    load(args.out)
    for name, value in [('summary.json', summary), ('counters.json', counters)]:
        (args.out / name).write_text(json.dumps(value, indent=2), encoding='utf-8')


def self_test():
    (HERE / 'target').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=HERE / 'target') as scratch:
        diagnostic = command([sys.executable, '-c',
                              'import sys; sys.stderr.write("field mismatch\\n"); sys.exit(73)'],
                             Path(scratch) / 'control.log', expected=73)
        assert 'field mismatch' in diagnostic
    for n in (1, 17, 4096):
        for r in (1, 3):
            expected = sum(frame * 17 + i * 13 + j * 101
                           for frame in range(r) for i in range(n) for j in range(4))
            assert oracle(n, r) == expected
    fields = [0, 101, 202, 303]
    swapped = [101, 0, 202, 303]
    assert sum(fields) == sum(swapped) and fields != swapped
    good = {key: 0 for key in KEYS}; good['checksum'] = oracle(17, 3)
    line = ' '.join(f'{key}={good[key]}' for key in ['ns'] + sorted(KEYS - {'ns'}))
    assert parse(line, 17, 3) == good
    try:
        parse(line.replace(f'checksum={good["checksum"]}', 'checksum=0'), 17, 3)
    except ValueError:
        pass
    else:
        raise AssertionError('Incorrect checksum accepted')
    print('Self-test passed: closed-form oracle, strict parser, sum-preserving field distinction. No builds/timings.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('stage', choices=['prepare', 'self-test', 'build', 'verify', 'measure'])
    parser.add_argument('--out', type=Path, default=HERE / 'target' / 'final')
    parser.add_argument('--baseline', type=Path, default=ROOT / 'reports/no-gc-allocators/tn-baseline.exe')
    parser.add_argument('--candidate', type=Path, default=ROOT / 'reports/no-gc-allocators/tn-final.exe')
    parser.add_argument('--compiler-ready', action='store_true')
    parser.add_argument('--timings-cleared', action='store_true')
    parser.add_argument('--gc', action='store_true', help='Also measure GC; explicit System blocks still release normally')
    parser.add_argument('--rounds', type=int, default=128)
    args = parser.parse_args()
    args.out = args.out.resolve(); args.baseline = args.baseline.resolve(); args.candidate = args.candidate.resolve()
    if not 1 <= args.rounds <= 65536:
        parser.error('rounds must be in [1,65536]')
    if args.stage == 'prepare': prepare()
    elif args.stage == 'self-test': self_test()
    elif args.stage == 'build': build(args)
    elif args.stage == 'verify': verify(args)
    else: measure(args)
