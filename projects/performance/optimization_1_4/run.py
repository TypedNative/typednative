"""Four production optimizations: serial preparation, independent counters, then paired ABBA."""
import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import statistics
import subprocess

from generate import CAPACITY, KINDS, source

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
NATIVE = HERE.parent/'native_data'
PINS = ROOT/'reports/optimization-1-4'
spec = importlib.util.spec_from_file_location('native_reference', NATIVE/'run.py')
native = importlib.util.module_from_spec(spec)
spec.loader.exec_module(native)
NATIVE_CASES = {5: 'simd4', 6: 'simd8', 7: 'scalar_slice', 10: 'vec4_factory', 11: 'inline_control'}
PROFILES = [('generic', 0), ('generic', 2), ('native', 2)]
LENGTHS = [0, 1, 3, 4, 7, 8, 9, 17, 257, CAPACITY]


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2) + '\n', encoding='utf-8')


def command(argv, log, env=None):
    result = subprocess.run(list(map(str, argv)), cwd=ROOT, env=env, capture_output=True,
                            text=True, encoding='utf-8', errors='replace', timeout=240)
    Path(log).write_text(result.stdout + result.stderr, encoding='utf-8')
    if result.returncode:
        raise RuntimeError(f'exit {result.returncode}: {argv}\n{result.stderr[-3000:]}')
    return result.stdout


def inputs():
    paths = [HERE/name for name in ['run.py', 'generate.py', 'bench.tn', 'support.c']]
    paths += [NATIVE/'bench.tn', NATIVE/'support.c', NATIVE/'run.py', HERE.parent/'support.c']
    return {str(path): digest(path) for path in paths}


def identity(compiler):
    return {'compiler': str(compiler), 'sha256': digest(compiler), 'sources': inputs()}


def assert_identity(record):
    assert digest(record['compiler']) == record['sha256'], 'Compiler pin changed'
    assert inputs() == record['sources'], 'Harness inputs changed; rerun preparation'


def oracle(kind, n, rounds):
    if kind == 7:
        return sum((i % 97 + 2) * 8 + (rounds + rounds//2)*64 for i in range(n))
    if kind == 2:
        values = [i % 97 for i in range(CAPACITY)]
        if rounds:
            values[0] = 1 + (rounds - 1) % 2
        return sum(values) * (2 if rounds else 1)
    bound = n if kind in (5, 6) else CAPACITY
    start = 3 if kind == 3 else 0
    # All values are integer multiples of 1/8. Independent integer arithmetic.
    original = sum((i % 97 + 2)*8 for i in range(CAPACITY))
    changed = sum((i % 97 + 2)*8 for i in range(start, bound))
    return original + changed * (rounds + rounds//2)


def execute(exe, suite, kind, n, rounds, log):
    env = {**os.environ, 'PERF_CASE': str(kind), 'PERF_N': str(n), 'PERF_ROUNDS': str(rounds)}
    output = command([exe], log, env)
    match = re.fullmatch(r'checksum=(\d+) ns=(\d+) allocs=(\d+) frees=(\d+)\s*', output)
    assert match, output
    row = dict(zip(['checksum', 'ns', 'allocs', 'frees'], map(int, match.groups())))
    expected = native.oracle(kind, n) if suite == 'native' else oracle(kind, n, rounds)
    assert row['checksum'] == expected, (suite, kind, n, rounds, row, expected)
    return row


def functions(ir):
    names = {link: name for name, link in re.findall(
        r'!DISubprogram\(name: "([^"]+)", linkageName: "([^"]+)"', ir)}
    return {names.get(m.group(1).strip('"'), m.group(1)): m.group(0) for m in re.finditer(
        r'^define[^\n]*@([^ (]+)\([^\n]*\).*?^}', ir, re.M | re.S)}


def evidence(raw, optimized):
    metadata = dict(re.findall(r'^!(\d+) = (.*)$', raw, re.M))
    records = {}
    selected = [*KINDS.values(), 'unknown_view', 'factory', 'scalars', 'vector4']
    for name, body in functions(raw).items():
        if name not in selected:
            continue
        opt = functions(optimized).get(name, '')
        gates = []
        for node in re.findall(r'!llvm.loop !(\d+)', body):
            refs = re.findall(r'!(\d+)', metadata[node])
            attrs = ' '.join(metadata.get(x, '') for x in refs if x != node)
            enabled = re.search(r'"llvm.loop.vectorize.enable", i1 (true|false)', attrs)
            gates.append(None if enabled is None else enabled.group(1) == 'true')
        records[name] = {
            'enabled_loops': gates,
            'vector_fadd_f32': len(re.findall(r'\bfadd\s+<\d+ x float>', opt)),
            'vector_fmul_f32': len(re.findall(r'\bfmul\s+<\d+ x float>', opt)),
            'vector_fadd_f64': len(re.findall(r'\bfadd\s+<\d+ x double>', opt)),
            'vector_fmul_f64': len(re.findall(r'\bfmul\s+<\d+ x double>', opt)),
            'vector_i32_loads': len(re.findall(r'load <\d+ x i32>', opt)),
            'vector_i32_stores': len(re.findall(r'store <\d+ x i32>', opt)),
            'memcpy_calls': opt.count('call void @llvm.memcpy'),
            'scalar_barriers': opt.count('call void @tn_black_box('),
            'external_range_calls_raw': body.count('call void @tn_bounds_check_range('),
            'internal_simd_range_calls_raw': body.count('call void @tn_simd_bounds_check_range('),
            'external_range_calls_optimized': opt.count('call void @tn_bounds_check_range('),
            'internal_simd_range_calls_optimized': opt.count('call void @tn_simd_bounds_check_range('),
            'alloc_calls_raw': len(re.findall(r'call ptr @tn_alloc(?:_desc)?\(', body)),
        }
    assert records, 'No named TN functions found; inspect debug names'
    return records


def build_one(compiler, fixture, support, exe, profile, opt, no_gc, out):
    flags = (['--no-gc'] if no_gc else []) + (['--target-cpu', 'native'] if profile == 'native' else [])
    return command([compiler, 'build', '--backend', 'llvm', f'-O{opt}', fixture,
                    '--link', support, '-o', exe, '--emit-llvm', '--emit-loops', *flags],
                   out/f'{exe.stem}-build.log')


def prepare(compiler, out):
    out.mkdir(parents=True, exist_ok=True)
    assert (HERE/'bench.tn').read_text(encoding='utf-8') == source(), 'Run generate.py'
    record = identity(compiler)
    os.environ['TN_TARGET_DIR'] = str(out/'tn_build')
    os.environ['TN_INCR_DIR'] = str(out/'tn_incr')
    os.environ['TN_RUNTIME_CACHE_DIR'] = str(out/'runtime_cache')
    support = out/'support.obj'
    command(['clang', '-O2', '-ffp-contract=off', '-D_CRT_SECURE_NO_WARNINGS', '-c',
             HERE/'support.c', '-o', support], out/'support-build.log')
    bins = {}; observations = {}; checks = []
    for suite, original in [('native', NATIVE/'bench.tn'), ('loops', HERE/'bench.tn')]:
        stock = out/f'{suite}_stock.tn'
        text = original.read_text(encoding='utf-8')
        text = 'function stock_count():u64{return 0;}\n' + text.replace(
            'mem.alloc_count()', 'stock_count()').replace('mem.free_count()', 'stock_count()')
        stock.write_text(text, encoding='utf-8')
        for profile, opt in PROFILES:
            for no_gc in [False, True]:
                key = f'{suite}_{profile}_O{opt}_{"nogc" if no_gc else "gc"}'
                exe = out/f'{key}.exe'
                output = build_one(compiler, stock, support, exe, profile, opt, no_gc, out)
                marker = "; ModuleID = 'typednative'"
                assert output.count(marker) == 1, key
                loops, raw = output.split(marker, 1)
                raw = marker + raw
                ll = out/f'{key}.ll'; ll.write_text(raw, encoding='utf-8')
                (out/f'{key}.loops').write_text(loops, encoding='utf-8')
                if opt == 2:
                    optimized = out/f'{key}.opt.ll'
                    flags = ['-march=native'] if profile == 'native' else []
                    common = ['clang', '-O2', '-ffp-contract=off', '-fno-slp-vectorize',
                              '-Wno-override-module', *flags]
                    command([*common, '-S', '-emit-llvm', ll, '-o', optimized], out/f'{key}-opt.log')
                    command([*common, '-S', ll, '-o', out/f'{key}.s'], out/f'{key}-asm.log')
                    observations[key] = evidence(raw, optimized.read_text(encoding='utf-8'))
                bins[key] = str(exe)
                cases = NATIVE_CASES if suite == 'native' else KINDS
                for kind in cases:
                    # Constant-size kernels ignore n, so repeat only the useful runtime-bound cases.
                    lengths = LENGTHS if suite == 'native' or kind in (5, 6, 7) else [CAPACITY]
                    for n in lengths:
                        rounds_set = [1, 3] if suite == 'native' else [0, 1, 3]
                        for rounds in rounds_set:
                            row = execute(exe, suite, kind, n, rounds, out/f'{key}-{kind}-{n}-{rounds}.log')
                            assert row['allocs'] == row['frees'] == 0, 'Stock binaries must have counters removed'
                            checks.append({'binary': key, 'suite': suite, 'kind': kind, 'n': n, 'rounds': rounds, **row})
                save(out/'verification.json', checks)
                print('prepared', key, flush=True)
    artifacts = [*map(Path, bins.values()), *out.glob('*.ll'), *out.glob('*.s'), *out.glob('*.loops'),
                 *out.glob('*_stock.tn'), support]
    assert_identity(record)
    manifest = {'identity': record, 'bins': bins, 'evidence': observations,
                'hashes': {str(p): digest(p) for p in artifacts},
                'clang': command(['clang', '--version'], out/'clang.log')}
    save(out/'manifest.json', manifest)
    negative_control(compiler, support, out)
    return manifest


def negative_control(compiler, support, out):
    # A checksum-preserving pair of corruptions must fail before producing a checksum.
    wrong = source().replace(' let checksum:u64=0;j=0;',
        ' dst[0]=dst[0]+1.0;dst[1]=dst[1]-1.0;\n let checksum:u64=0;j=0;', 1)
    assert wrong != source()
    fixture = out/'wrong_fields.tn'; fixture.write_text(wrong, encoding='utf-8')
    exe = out/'wrong_fields.exe'
    build_one(compiler, fixture, support, exe, 'generic', 2, True, out)
    p = subprocess.run([str(exe)], env={**os.environ, 'PERF_CASE': '1', 'PERF_N': '4096',
                                     'PERF_ROUNDS': '3'}, capture_output=True, text=True, timeout=20)
    assert p.returncode != 0 and 'native field mismatch' in p.stderr, (p.returncode, p.stdout, p.stderr)
    save(out/'negative-control.json', {'exit': p.returncode, 'stderr': p.stderr,
         'control': 'sum-preserving destination[0]+=1, destination[1]-=1'})


def load(out):
    manifest = json.loads((out/'manifest.json').read_text())
    assert_identity(manifest['identity'])
    assert all(digest(p) == h for p, h in manifest['hashes'].items()), 'Prepared artifact changed'
    return manifest


def counters(compiler, out):
    manifest = load(out)
    assert manifest['identity'] == identity(compiler)
    records = []
    directory = out/'counters'; directory.mkdir(exist_ok=True)
    os.environ['TN_TARGET_DIR'] = str(directory/'tn_build')
    os.environ['TN_INCR_DIR'] = str(directory/'tn_incr')
    for suite, fixture in [('native', NATIVE/'bench.tn'), ('loops', HERE/'bench.tn')]:
        for profile, opt in PROFILES:
            for no_gc in [False, True]:
                key = f'{suite}_{profile}_O{opt}_{"nogc" if no_gc else "gc"}'
                exe = directory/f'{key}.exe'
                build_one(compiler, fixture, out/'support.obj', exe, profile, opt, no_gc, directory)
                cases = NATIVE_CASES if suite == 'native' else KINDS
                for kind in cases:
                    for n, rounds in ([(17, 3), (4096, 64)] if suite == 'native' else [(17, 3), (4096, 3)]):
                        row = execute(exe, suite, kind, n, rounds, directory/f'{key}-{kind}-{n}.log')
                        if no_gc:
                            assert row['allocs'] == row['frees'], (key, kind, row)
                        if suite != 'native' or kind != 10:
                            assert row['allocs'] == row['frees'] == 0, (key, kind, row)
                        records.append({'binary': key, 'suite': suite, 'kind': kind, 'n': n,
                                        'rounds': rounds, 'exe_sha256': digest(exe), **row})
                save(out/'allocation-diagnostics.json', records)
    assert_identity(manifest['identity'])
    print('counted', len(records), 'separate executions; no timing samples collected', flush=True)


def candidate_evidence(baseline, candidate):
    assertions = []
    for profile in ['generic', 'native']:
        for mode in ['gc', 'nogc']:
            key = f'loops_{profile}_O2_{mode}'
            record = candidate['evidence'][key]
            for kind, name in KINDS.items():
                ev = record[name]
                if kind == 7:
                    continue
                assert any(ev['enabled_loops']), (key, name, ev)
                if kind != 2:
                    suffix = 'f64' if kind in (1, 3) else 'f32'
                    assert ev[f'vector_fadd_{suffix}'] and ev[f'vector_fmul_{suffix}'], (key, name, ev)
                else:
                    assert ev['vector_i32_loads'] or ev['memcpy_calls'], (key, name, ev)
                assert ev['scalar_barriers'] >= 2, (key, name, ev)
            ev = record['unknown_view']
            assert ev['enabled_loops'] and not any(ev['enabled_loops']), (key, ev)
            key = f'native_{profile}_O2_{mode}'
            old = baseline['evidence'][key]['scalars']
            new = candidate['evidence'][key]['scalars']
            assert old['external_range_calls_raw'] == 6, old
            assert new['external_range_calls_raw'] == 0 and new['internal_simd_range_calls_raw'] == 6, new
            assert new['internal_simd_range_calls_optimized'] == 0, new
            assertions.append({'profile': profile, 'mode': mode, 'vector_and_guard_checks': 'pass'})
    return assertions


def timings(out, repeats, clearance):
    assert clearance, 'Parent full gates/final pin/serial timing clearance required'
    assert repeats >= 16 and repeats % 2 == 0, 'At least 16 balanced samples per compiler'
    manifests = {label: load(out/label) for label in ['baseline', 'candidate']}
    assert Path(manifests['candidate']['identity']['compiler']) == (PINS/'tn-final.exe').resolve(), 'Final pin only'
    assert manifests['baseline']['identity']['sources'] == manifests['candidate']['identity']['sources']
    gates = candidate_evidence(manifests['baseline'], manifests['candidate'])
    allocations = {label: json.loads((out/label/'allocation-diagnostics.json').read_text())
                   for label in manifests}
    decisive = {}
    for label, rows in allocations.items():
        matches = [r for r in rows if r['suite'] == 'native' and r['kind'] == 10
                   and r['n'] == 4096 and r['rounds'] == 64 and '_O2_' in r['binary']]
        assert len(matches) == 4, matches
        expected = 262144 if label == 'baseline' else 0
        assert all(r['allocs'] == expected for r in matches), (label, matches)
        decisive[label] = matches
    save(out/'production-evidence.json', {'vector_and_guard_checks': gates, 'factory_counts': decisive})
    samples = []
    logdir = out/'timing_logs'; logdir.mkdir(exist_ok=True)
    for suite, kinds in [('native', NATIVE_CASES), ('loops', KINDS)]:
        for profile in ['generic', 'native']:
            for mode in ['gc', 'nogc']:
                for kind, name in kinds.items():
                    n, rounds = (4096, 64) if suite == 'native' and kind in (10, 11) else (4096, 1000)
                    if suite == 'native' and kind in (5, 6, 7):
                        n, rounds = 65536, 32
                    key = f'{suite}_{profile}_O2_{mode}'
                    for warm in range(2):
                        for label in manifests:
                            execute(manifests[label]['bins'][key], suite, kind, n, rounds,
                                    logdir/f'{key}-{kind}-{label}-warm{warm}.log')
                    # Alternating AB then BA gives consecutive ABBA blocks and equal positions.
                    for rep in range(repeats):
                        order = ['baseline', 'candidate'] if rep % 2 == 0 else ['candidate', 'baseline']
                        for label in order:
                            row = execute(manifests[label]['bins'][key], suite, kind, n, rounds,
                                          logdir/f'{key}-{kind}-{label}-{rep}.log')
                            samples.append({'suite': suite, 'profile': profile, 'mode': mode,
                                            'kind': kind, 'name': name, 'compiler': label,
                                            'rep': rep, 'n': n, 'rounds': rounds, **row})
                            save(out/'samples.json', samples)
                    print('timed', suite, profile, mode, name, flush=True)
    for manifest in manifests.values():
        assert_identity(manifest['identity'])
        assert all(digest(p) == h for p, h in manifest['hashes'].items())
    summaries = []
    for suite, kinds in [('native', NATIVE_CASES), ('loops', KINDS)]:
        for profile in ['generic', 'native']:
            for mode in ['gc', 'nogc']:
                for kind, name in kinds.items():
                    record = {'suite': suite, 'profile': profile, 'mode': mode, 'name': name}
                    for label in manifests:
                        times = [r['ns']/1e6 for r in samples if
                                 (r['suite'], r['profile'], r['mode'], r['kind'], r['compiler']) ==
                                 (suite, profile, mode, kind, label)]
                        assert len(times) == repeats
                        record[label] = {'median_ms': statistics.median(times), 'min_ms': min(times),
                                         'max_ms': max(times)}
                    record['speedup'] = record['baseline']['median_ms']/record['candidate']['median_ms']
                    summaries.append(record)
    save(out/'summary.json', {'repeat': repeats, 'sample_count': len(samples), 'rows': summaries})


def self_test():
    assert oracle(7, 1, 3) == 272
    assert oracle(2, 0, 0) == sum(i % 97 for i in range(CAPACITY))
    assert oracle(1, 0, 3) == oracle(4, 0, 3)
    assert oracle(5, 0, 3) == oracle(6, 0, 3)
    assert oracle(3, 0, 3) < oracle(1, 0, 3)
    assert 'let a:[f32]=[' in source()
    print('PASS independent exact integer oracles and fresh-slice generator')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('stage', choices=['self-test', 'prepare', 'counters', 'timings'])
    parser.add_argument('--label', choices=['baseline', 'candidate'], default='baseline')
    parser.add_argument('--compiler', type=Path)
    parser.add_argument('--out', type=Path, default=HERE/'target/final')
    parser.add_argument('--repeat', type=int, default=16)
    parser.add_argument('--parent-cleared-timings', action='store_true')
    args = parser.parse_args()
    if args.stage == 'self-test':
        self_test(); return
    compiler = (args.compiler or PINS/('tn-baseline.exe' if args.label == 'baseline' else 'tn-final.exe')).resolve()
    out = args.out.resolve()
    if args.stage == 'prepare':
        prepare(compiler, out/args.label)
    elif args.stage == 'counters':
        counters(compiler, out/args.label)
    else:
        timings(out, args.repeat, args.parent_cleared_timings)


if __name__ == '__main__':
    main()
