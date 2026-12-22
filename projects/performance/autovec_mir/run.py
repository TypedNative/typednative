"""Actual TN fixed-array kernels. No Cargo; final timings require explicit coordination."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import statistics
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
LENGTHS = [0, 1, 3, 7, 8, 9, 17, 33, 257]
HEADER = '''import core.mem;
import core.testing;
import alloc.array;
extern(native) function perf_rounds():u64;
extern(native) function perf_n():u64;
extern(native) function perf_now():u64;
extern(native) function native_audit(actual:f32,expected:f32):u64;
function f(v:usize):f32 {return try try_cast<f32>(v) else {testing.assert(false);return 0.0;};}
function u(v:u64):usize {return try try_cast<usize>(v) else {testing.assert(false);return 0;};}
'''


def kernel(n, kind):
    name = f'{kind}_{n}'
    bound = 'a.len()' if kind == 'length' else str(n)
    # A recurrence only across the OUTER loop makes every repetition observable.
    operation = 'dst[i]=dst[i]+a[i]*seed;'
    if kind == 'copy':
        operation = 'dst[i]=a[i];'
    return f'''function {name}(rounds:usize):void {{
 let a:[f32;{n}]=[0.0;{n}];let dst:[f32;{n}]=[0.0;{n}];
 let j:usize=0;while(j<{n}){{a[j]=f(j%97)*0.125+0.25;j=j+1;}}
 let initial=mem.black_box<f32>(1.0);
 let start=perf_now();let r:usize=0;
 while(r<rounds){{
  let seed=mem.black_box<f32>(initial+f(r%2));
  {'a[0]=seed;' if kind == 'copy' and n else ''}
  let i:usize=0;while(i<{bound}){{{operation}i=i+1;}}
  r=r+1;
 }}
 let elapsed=perf_now()-start;
 let checksum:u64=0;j=0;
 while(j<{n}){{
  let original=f(j%97)*0.125+0.25;
  let expected={'original*f(rounds+rounds/2)' if kind != 'copy' else 'original'};
  {'if(j==0 && rounds>0){expected=initial+f((rounds-1)%2);}' if kind == 'copy' else ''}
  {'if(rounds==0){expected=0.0;}' if kind == 'copy' else ''}
  checksum=checksum+native_audit(dst[j],expected);
  let source_expected=original;
  {'if(j==0 && rounds>0){source_expected=initial+f((rounds-1)%2);}' if kind == 'copy' else ''}
  checksum=checksum+native_audit(a[j],source_expected);
  j=j+1;
 }}
 print("{name} checksum=");print(checksum);print(" ns=");println(elapsed);
}}
'''


NEGATIVES = '''function shifted():void {
 let a:[f32;33]=[1.0;33];let i:usize=0;
 while(i<32){a[i+1]=a[i]+1.0;i=i+1;}
 i=0;while(i<33){testing.assert(a[i]==f(i+1));i=i+1;}
}
function integers():void {
 let a:[i32;33]=[1;33];let i:usize=0;
 while(i<33){a[i]=a[i]+2;i=i+1;}
 i=0;while(i<33){testing.assert(a[i]==3);i=i+1;}
}
function dynamic(write a:Slice<f32>):void {
 let i:usize=0;while(i<a.len()){a[i]=a[i]*0.5+1.0;i=i+1;}
}
function negatives():void {
 shifted();integers();let a=array.Array<f32>.with_capacity(33);
 let i:usize=0;while(i<33){a.push(2.0);i=i+1;}
 {let write data=a.slice_mut();dynamic(write data);}
 {let data=a.slice();i=0;while(i<33){testing.assert(data[i]==2.0);i=i+1;}}
 println("negatives ok");
}
'''


def source():
    text = HEADER
    for kind in ['constant', 'length', 'copy']:
        for n in [*LENGTHS, 4096]:
            text += kernel(n, kind)
    text += NEGATIVES
    text += 'function main():void {let rounds=u(perf_rounds());\n'
    text += 'if(perf_n()==4096){constant_4096(rounds);length_4096(rounds);}\nelse{\n'
    for kind in ['constant', 'length', 'copy']:
        for n in LENGTHS:
            text += f'{kind}_{n}(rounds);\n'
    return text + 'negatives();}\n}\n'


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def command(argv, log, env=None):
    p = subprocess.run(list(map(str, argv)), cwd=ROOT, env=env,
                       capture_output=True, text=True, encoding='utf-8', errors='replace', timeout=180)
    Path(log).write_text(p.stdout + p.stderr, encoding='utf-8')
    if p.returncode:
        raise RuntimeError(f'exit {p.returncode}: {argv}\n{p.stderr[-3000:]}')
    return p.stdout


def oracle(kind, n, rounds):
    # Integer units of 1/8, all fixture arithmetic exact in f32 at <=2000 rounds.
    values = [i % 97 + 2 for i in range(n)]
    if kind == 'copy':
        if n and rounds:
            values[0] = 8 * (1 + (rounds - 1) % 2)
        return (sum(values) * 2 if rounds else sum(values)) * 8
    return sum(values) * (rounds + rounds // 2 + 1) * 8


def execute(exe, n, rounds, log):
    output = command([exe], log, {**os.environ, 'PERF_N': str(n), 'PERF_ROUNDS': str(rounds)})
    rows = []
    for line in output.splitlines():
        if line == 'negatives ok':
            continue
        m = re.fullmatch(r'(constant|length|copy)_(\d+) checksum=(\d+) ns=(\d+)', line)
        assert m, line
        kind, count, checksum, ns = m.groups()
        assert int(checksum) == oracle(kind, int(count), rounds), line
        rows.append(dict(kind=kind, n=int(count), checksum=int(checksum), ns=int(ns)))
    assert len(rows) == (2 if n == 4096 else 3 * len(LENGTHS)), output
    assert n == 4096 or 'negatives ok' in output
    return rows


def functions(ir):
    names = {link: name for name, link in re.findall(
        r'!DISubprogram\(name: "([^"]+)", linkageName: "([^"]+)"', ir)}
    return {names.get(m.group(1).strip('"'), m.group(1)): m.group(0) for m in re.finditer(
        r'^define[^\n]*@([^ (]+)\([^\n]*\).*?^}', ir, re.M | re.S)}


def ir_evidence(ir, loops):
    records = {}
    for name, body in functions(ir).items():
        if any(s in name for s in ['constant_4096', 'length_4096', 'shifted', 'integers', 'dynamic']):
            records[name] = {
                'vector_fadd': len(re.findall(r'\bfadd\s+<\d+ x float>', body)),
                'vector_fmul': len(re.findall(r'\bfmul\s+<\d+ x float>', body)),
                'scalar_fadd': len(re.findall(r'\bfadd\s+float', body)),
                'scalar_fmul': len(re.findall(r'\bfmul\s+float', body)),
                'opaque_barriers': body.count('call void @tn_black_box('),
            }
    assert records, 'No measured functions in optimized IR'
    return {'functions': records, 'loop_dump': loops}


def gate_evidence(ir):
    metadata = dict(re.findall(r'^!(\d+) = (.*)$', ir, re.M))
    records = {}
    for name, body in functions(ir).items():
        if any(s in name for s in ['constant_4096', 'length_4096', 'shifted', 'integers', 'dynamic']):
            enabled = []
            for node in re.findall(r'!llvm.loop !(\d+)', body):
                references = re.findall(r'!(\d+)', metadata[node])
                attrs = ' '.join(metadata[x] for x in references if x != node)
                m = re.search(r'"llvm.loop.vectorize.enable", i1 (true|false)', attrs)
                assert m, (name, node, attrs)
                enabled.append(m.group(1) == 'true')
            records[name] = enabled
    assert len(records) == 5, records
    for name, enabled in records.items():
        if any(x in name for x in ['shifted', 'integers', 'dynamic']):
            assert enabled and not any(enabled), (name, enabled)
        else:
            assert sum(enabled) == 1, (name, enabled)
    return records


def self_test():
    assert oracle('constant', 1, 3) == 80
    assert oracle('copy', 1, 3) == 128
    assert oracle('copy', 1, 0) == 16
    sample = 'define void @constant_4096() {\n %x = fadd <4 x float> zeroinitializer, zeroinitializer\n}\n'
    assert ir_evidence(sample, '')['functions']['constant_4096']['vector_fadd'] == 1
    assert 'mem.black_box<f32>' in source()


def negative_control(compiler, support, out):
    fixture = out/'wrong_fields.tn'
    # Preserve the sum but corrupt two distinct output fields after timing.
    bad = kernel(3, 'constant').replace(' let checksum:u64=0;',
        ' dst[0]=dst[0]+1.0;dst[1]=dst[1]-1.0;\n let checksum:u64=0;')
    fixture.write_text(HEADER + bad + 'function main():void {constant_3(3);}\n', encoding='utf-8')
    exe = out/'wrong-fields.exe'
    command([compiler, 'build', '--backend', 'llvm', '-O2', '--no-gc', fixture,
             '--link', support, '-o', exe], out/'wrong-fields-build.log')
    p = subprocess.run([str(exe)], capture_output=True, text=True, timeout=15)
    assert p.returncode != 0 and 'native field mismatch' in p.stderr, (p.returncode, p.stdout, p.stderr)
    (out/'negative-control.json').write_text(json.dumps(
        {'exit': p.returncode, 'stderr': p.stderr, 'control': 'sum-preserving two-field corruption'}, indent=2))


def verify_vectors(manifest):
    for key, ev in manifest['evidence'].items():
        for kernel_name in ['constant_4096', 'length_4096']:
            matches = [v for k, v in ev['functions'].items() if kernel_name in k]
            assert len(matches) == 1, (key, kernel_name, matches)
            v = matches[0]
            if key.endswith('candidate'):
                assert v['vector_fadd'] and v['vector_fmul'] and v['opaque_barriers'] >= 2, (key, v)
            else:
                assert not v['vector_fadd'] and not v['vector_fmul'], (key, v)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--candidate', type=Path, default=ROOT/'reports/autovec-implementation/tn-final.exe')
    p.add_argument('--baseline', type=Path, default=ROOT/'reports/autovec/tn.exe')
    p.add_argument('--out', type=Path, default=HERE/'target/final')
    p.add_argument('--prepare-only', action='store_true')
    p.add_argument('--skip-build', action='store_true')
    p.add_argument('--timings-coordinated', action='store_true')
    p.add_argument('--repeat', type=int, default=16)
    p.add_argument('--rounds', type=int, default=2000)
    p.add_argument('--self-test', action='store_true')
    args = p.parse_args(); self_test()
    if args.self_test:
        print('PASS oracle and IR parser self-checks'); return
    assert args.repeat >= 15 and args.repeat % 2 == 0, 'Even repetitions >=16 balance AB/BA order'
    assert 0 < args.rounds <= 2000
    out = args.out.resolve(); out.mkdir(parents=True, exist_ok=True)
    fixture = HERE/'bench.tn'
    assert fixture.read_text(encoding='utf-8') == source(), 'Regenerate bench.tn with --generate'
    compilers = {'baseline': args.baseline.resolve(), 'candidate': args.candidate.resolve()}
    assert compilers['candidate'] == (ROOT/'reports/autovec-implementation/tn-final.exe').resolve(), 'Use the final pin only; never hold target/debug/tn.exe during Cargo gates'
    os.environ['TN_TARGET_DIR'] = str(out/'tn_build')
    os.environ['TN_INCR_DIR'] = str(out/'tn_incr')
    os.environ['TN_RUNTIME_CACHE_DIR'] = str(out/'runtime_cache')
    inputs = [Path(__file__), fixture, HERE.parent/'native_data/support.c', HERE.parent/'support.c']
    identity = {'sources': {str(x): digest(x) for x in inputs},
                'compilers': {k: {'path': str(v), 'sha256': digest(v)} for k, v in compilers.items()}}
    manifest_path = out/'manifest.json'
    if args.skip_build:
        manifest = json.loads(manifest_path.read_text())
        assert manifest['identity'] == identity, 'Inputs changed; rebuild required'
        assert all(digest(path) == h for path, h in manifest['hashes'].items())
    else:
        support = out/'support.obj'
        command(['clang', '-O2', '-ffp-contract=off', '-D_CRT_SECURE_NO_WARNINGS', '-c',
                 HERE.parent/'native_data/support.c', '-o', support], out/'support-build.log')
        bins = {}; evidence = {}; gates = {}
        for profile, opt in [('generic', 0), ('generic', 2), ('native', 2)]:
            for no_gc in [False, True]:
                for label, compiler in compilers.items():
                    key = f'{profile}_O{opt}_{"nogc" if no_gc else "gc"}_{label}'
                    exe = out/f'{key}.exe'
                    flags = (['--no-gc'] if no_gc else []) + (['--target-cpu', 'native'] if profile == 'native' else [])
                    output = command([compiler, 'build', '--backend', 'llvm', f'-O{opt}', fixture,
                                      '--link', support, '-o', exe, '--emit-llvm', '--emit-loops', *flags], out/f'{key}-build.log')
                    marker = "; ModuleID = 'typednative'"
                    assert output.count(marker) == 1
                    loops, ir = output.split(marker, 1)
                    ll = out/f'{key}.ll'; ll.write_text(marker + ir, encoding='utf-8')
                    (out/f'{key}.loops').write_text(loops, encoding='utf-8')
                    if label == 'candidate':
                        gates[key] = gate_evidence(marker + ir)
                    if opt == 2:
                        optimized = out/f'{key}.opt.ll'
                        # Match the driver's strict clang policy; inspect the compiled TN IR,
                        # never a replacement C kernel. Match link::build_llvm_kind.
                        command(['clang', '-S', '-emit-llvm', '-O2', '-ffp-contract=off', '-fno-slp-vectorize',
                                 '-Wno-override-module', *(['-march=native'] if profile == 'native' else []),
                                 ll, '-o', optimized], out/f'{key}-opt.log')
                        evidence[key] = ir_evidence(optimized.read_text(), loops)
                    bins[key] = str(exe)
                    print('built', key, flush=True)
        files = [*map(Path, bins.values()), *out.glob('*.ll'), *out.glob('*.loops'), support]
        manifest = {'identity': identity, 'bins': bins, 'evidence': evidence, 'gates': gates,
                    'hashes': {str(x): digest(x) for x in files},
                    'clang': command(['clang', '--version'], out/'clang.log')}
        manifest_path.write_text(json.dumps(manifest, indent=2))
    verify_vectors(manifest)
    negative_control(compilers['candidate'], out/'support.obj', out)
    checks = []
    for key, exe in manifest['bins'].items():
        for rounds in [0, 1, 2, 3, 7]:
            rows = execute(exe, 0, rounds, out/f'{key}-edge-{rounds}.log')
            checks.append({'binary': key, 'rounds': rounds, 'rows': rows})
        rows = execute(exe, 4096, 3, out/f'{key}-large.log')
        checks.append({'binary': key, 'rounds': 3, 'rows': rows})
    (out/'verification.json').write_text(json.dumps(checks, indent=2))
    print('PASS', len(checks), 'full-field executions', flush=True)
    assert all(digest(v['path']) == v['sha256'] for v in identity['compilers'].values()), 'Compiler changed during verification'
    if args.prepare_only:
        return
    assert args.candidate.resolve() == (ROOT/'reports/autovec-implementation/tn-final.exe').resolve(), 'Final timings require final pin'
    assert args.timings_coordinated, 'Wait for test timing coordination, then pass --timings-coordinated'
    samples = []
    for profile in ['generic', 'native']:
        for mode in ['gc', 'nogc']:
            for warm in range(2):
                for label in ['baseline', 'candidate']:
                    key = f'{profile}_O2_{mode}_{label}'
                    execute(manifest['bins'][key], 4096, args.rounds, out/f'{key}-warm-{warm}.log')
            for rep in range(args.repeat):
                for label in (['baseline', 'candidate'] if rep % 2 == 0 else ['candidate', 'baseline']):
                    key = f'{profile}_O2_{mode}_{label}'
                    rows = execute(manifest['bins'][key], 4096, args.rounds, out/f'{key}-sample-{rep}.log')
                    samples.extend({'profile': profile, 'mode': mode, 'compiler': label, 'rep': rep, **r} for r in rows)
                    (out/'samples.json').write_text(json.dumps(samples, indent=2))
    summaries = []
    for profile in ['generic', 'native']:
        for mode in ['gc', 'nogc']:
            for kind in ['constant', 'length']:
                row = {'profile': profile, 'mode': mode, 'kind': kind}
                for label in ['baseline', 'candidate']:
                    times = [r['ns']/1e6 for r in samples if (r['profile'], r['mode'], r['kind'], r['compiler']) == (profile, mode, kind, label)]
                    row[label] = {'median_ms': statistics.median(times), 'min_ms': min(times), 'max_ms': max(times)}
                row['speedup'] = row['baseline']['median_ms']/row['candidate']['median_ms']
                summaries.append(row)
    # Catch compilers rebuilt during a run and scripts changed mid-measurement.
    assert all(digest(v['path']) == v['sha256'] for v in identity['compilers'].values())
    assert all(digest(x) == h for x, h in identity['sources'].items())
    (out/'summary.json').write_text(json.dumps({'rounds': args.rounds, 'repeat': args.repeat, 'rows': summaries}, indent=2))
    print(json.dumps(summaries, indent=2))


if __name__ == '__main__':
    if '--generate' in os.sys.argv:
        (HERE/'bench.tn').write_text(source(), encoding='utf-8')
    else:
        main()
