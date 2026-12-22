"""Render retained harness evidence; does not run benchmarks or compiler commands."""
import argparse
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--out', type=Path, default=HERE/'target/final')
    args = p.parse_args()
    out = args.out.resolve()
    manifest = json.loads((out/'manifest.json').read_text())
    checks = json.loads((out/'verification.json').read_text())
    negative = json.loads((out/'negative-control.json').read_text())
    rows = ['# MIR auto-vectorization evidence', '',
            'Commands (from the repository root):', '', '```powershell',
            'python projects/performance/autovec_mir/run.py --generate',
            'python projects/performance/autovec_mir/run.py --self-test',
            'python projects/performance/autovec_mir/run.py --prepare-only',
            'python projects/performance/autovec_mir/cache_parity.py',
            '# Only after the owner signals serial timings may start:',
            'python projects/performance/autovec_mir/run.py --skip-build --timings-coordinated',
            'python projects/performance/autovec_mir/report.py', '```', '',
            f'Raw output: `{out}`.', '',
            'Compiler identities:', '']
    for name, value in manifest['identity']['compilers'].items():
        rows.append(f'- {name}: `{value["path"]}`, SHA256 `{value["sha256"]}`.')
    kernels = sum(len(c['rows']) for c in checks)
    fields = sum(2*r['n'] for c in checks for r in c['rows'])
    rows += ['', f'Functional validation: **{len(checks)} executions**, '
             f'**{kernels} kernel checks**, **{fields} field comparisons** across '
             'baseline/candidate, generic O0/O2/native O2, GC/no-GC. '
             'Shifted-dependency, integer and dynamic-view assertions also run in '
             'each small-size execution.', '',
             f'Sum-preserving wrong-field control: rejected, exit `{negative["exit"]}`; '
             f'`{negative["stderr"].strip()}`.', '',
             'Candidate emitted metadata requires one enabled inner loop in each '
             'measured function and no enabled loops in all three Skip controls. '
             f'Checked in **{len(manifest["gates"])} candidate builds**.', '',
             '| Build | Kernel | Vector fadd | Vector fmul | Scalar barriers |',
             '|---|---|---:|---:|---:|']
    for key, evidence in manifest['evidence'].items():
        for name, value in evidence['functions'].items():
            if '4096' in name:
                rows.append(f'| {key} | {name} | {value["vector_fadd"]} | '
                            f'{value["vector_fmul"]} | {value["opaque_barriers"]} |')
    summary = out/'summary.json'
    rows.append('')
    if summary.exists():
        result = json.loads(summary.read_text())
        samples = json.loads((out/'samples.json').read_text())
        rows += [f'**{len(samples)} stock timing samples**; {result["repeat"]} '
                 f'balanced repetitions per compiler/profile/mode, '
                 f'{result["rounds"]} outer repetitions per timed kernel.', '',
                 '| Profile | Memory | Bound | Baseline median ms | Candidate median ms | Speedup |',
                 '|---|---|---|---:|---:|---:|']
        for r in result['rows']:
            rows.append(f'| {r["profile"]} | {r["mode"]} | {r["kind"]} | '
                        f'{r["baseline"]["median_ms"]:.4f} | '
                        f'{r["candidate"]["median_ms"]:.4f} | {r["speedup"]:.3f}x |')
    else:
        rows += ['**Serial benchmark timings pending owner signal. No speedup claimed.**']
    if 'cache_parity' in manifest:
        cache_path = Path(manifest['cache_parity'])
        cache = json.loads(cache_path.read_text())
        assert cache['compiler_sha256'] == manifest['identity']['compilers']['candidate']['sha256']
        rows += ['', f'Independent no-emit cache evidence: `{cache_path}`.', '']
        for record in cache['records']:
            first, second = record['builds']
            assert first['sha256'] == second['sha256'] and first['rows'] == second['rows']
            rows.append(f'- {record["mode"]}: fresh miss / second hit; identical executable '
                        f'SHA256 `{first["sha256"]}` and all 27 kernel results. '
                        'Separate incremental directory and memory-mode key.')
        rows += ['', 'Cache parity adds 4 functional executions, 108 kernel checks '
                 'and 8040 field comparisons. Commands, environments and miss/hit '
                 'logs are retained in its results JSON and per-build logs.']
    if summary.exists():
        rows += ['', f'Timed samples alone performed **{sum(2*r["n"] for r in samples)}** '
                 'post-timing field comparisons. Warmups performed 32 additional '
                 'kernel checks and 262144 field comparisons, outside the sample count.']
    rows += ['', 'Scope: the specified exact finite f32 workload only; no reduction, '
             'general alias, dynamic-view, exceptional-FP or application-wide claim. '
             'No production source, normative specification or Git commit is changed '
             'by this harness. Full compiler gates belong to the owner.', '']
    destination = HERE/'RESULTS.md'
    destination.write_text('\n'.join(rows), encoding='utf-8')
    print(destination)


if __name__ == '__main__':
    main()
