"""Render retained evidence only. Never builds, launches kernels, or starts timings."""
import argparse
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent


def interpretation(out):
    path = out/'summary.json'
    if not path.exists():
        return []
    data = json.loads(path.read_text())
    rows = {(r['profile'], r['mode'], r['name']): r for r in data['rows']}
    lines = ['## Measured stages 1–4', '',
             'Completed corrected candidate `52085…`; the `5905…` preparation is archived '
             'separately and contributes no candidate timing samples. The unchanged baseline '
             'is reused byte for byte. Ratios below are baseline/candidate median time; '
             'values greater than one mean a shorter candidate interval.', '',
             '| Stage | Native O2 kernel | GC ratio | No-GC ratio |',
             '|---|---|---:|---:|']
    for stage, name in [(1, 'vec4_factory'), (2, 'simd4'), (2, 'simd8'),
                        (3, 'fresh_f32'), (3, 'bounded_length'),
                        (4, 'fixed_f64'), (4, 'nonzero_f64'), (4, 'bounded_capacity')]:
        lines.append(f'| {stage} | {name} | {rows["native", "gc", name]["speedup"]:.3f}× | '
                     f'{rows["native", "nogc", name]["speedup"]:.3f}× |')
    lines += ['', '**Stage 1 allocation result: 262144 → 0** for 4096 × 64 factory '
              'calls in all four O2 profile/memory combinations. Baseline no-GC frees '
              '262144; candidate allocates/frees zero in the interval. Setup construction '
              'is excluded. Stage 2 retains actual production guards and explicit SIMD '
              'instructions. Stages 3–4 have vector arithmetic in optimized TN IR; '
              '`integer_copy` is functional/IR-only and has no throughput headline.', '',
              '**Control regressions are retained prominently.** Generic O2 '
              f'`library_unknown` is {rows["generic", "gc", "library_unknown"]["speedup"]:.3f}× GC / '
              f'{rows["generic", "nogc", "library_unknown"]["speedup"]:.3f}× no-GC. '
              'Its loops remain Skip; these samples show a slowdown, not a neutral control. '
              'Controls move in both directions:', '',
              '| Control | Generic GC | Generic no-GC | Native GC | Native no-GC |',
              '|---|---:|---:|---:|---:|']
    for name in ['library_unknown', 'inline_control', 'scalar_slice']:
        ratios = [rows[p, m, name]['speedup'] for p in ['generic', 'native'] for m in ['gc', 'nogc']]
        lines.append(f'| {name} | ' + ' | '.join(f'{v:.3f}×' for v in ratios) + ' |')
    lines += ['', f'The generic no-GC inline control is '
              f'{rows["generic", "nogc", "inline_control"]["speedup"]:.3f}× on an approximately '
              '0.14–0.20 ms median interval. Short-interval variation is visible; there is '
              '**no confident performance-neutrality claim** and no additional trial or '
              'causal diagnosis. The large kernel gains are specific to these fixtures, '
              'not an application-wide speedup. Complete per-case medians and min/max '
              'are retained in `summary.json`; the full table below includes regressions.', '']
    complete = out/'measurement-complete.json'
    if complete.exists():
        record = json.loads(complete.read_text())
        lines += ['## Exact validation and measurement counts', '',
                  f'- {record["stock_configurations"]} stock configurations and '
                  f'{record["separate_counted_configurations"]} separate counted configurations.',
                  f'- {record["functional_executions"]} preparation executions, '
                  f'{record["counter_executions"]} counted executions, '
                  f'{record["negative_controls"]} rejected wrong-field controls.',
                  f'- {record["samples_total"]} stock samples: {record["reportable_samples"]} '
                  f'reportable plus {record["integer_copy_diagnostic_samples"]} integer-copy diagnostics; '
                  f'{record["warmup_executions"]} warmup executions.',
                  f'- {record["repeat_per_compiler_case"]} samples per compiler/case in '
                  'eight consecutive balanced ABBA blocks.',
                  '- Compiler/source/artifact hashes validated before and after timing; '
                  'parent independently verified all 159 retained preparation artifact hashes, '
                  'sample oracles, ABBA ordering and recomputed medians.',
                  '- Parent final gates: nextest 2301/2301, directive corpus 2294/2294; '
                  'build/check/clippy/fmt/doctest/frozen-C/status/gaps passed.', '']
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, default=HERE/'target/final')
    parser.add_argument('--report', type=Path, default=HERE/'RESULTS.md')
    args = parser.parse_args()
    out = args.out.resolve()
    lines = ['# Optimization 1–4 production evidence', '', f'Raw evidence: `{out}`.', '',
             'The retained runs use actual TypedNative compiler output. Setup and every-field '
             'verification are outside each kernel interval. Stock binaries remove allocation '
             'counter calls; separate counted binaries retain them. No C/Rust comparison is '
             'claimed by this focused TN baseline/candidate suite.', '']
    lines += interpretation(out)
    for label in ['baseline', 'candidate']:
        directory = out/label
        path = directory/'manifest.json'
        if not path.exists():
            lines += [f'**{label}: not prepared.**', '']
            continue
        manifest = json.loads(path.read_text())
        identity = manifest['identity']
        checks = json.loads((directory/'verification.json').read_text())
        fields = 0
        for row in checks:
            if row['suite'] == 'loops':
                fields += row['n'] if row['kind'] == 7 else 8192
            else:
                fields += row['n'] * (4 if row['kind'] in (10, 11) else 1)
        lines += [f'## {label}', '', f'Compiler: `{identity["compiler"]}`; SHA256 `{identity["sha256"]}`.', '',
                  f'**{len(checks)} functional executions**, **{fields} field comparisons**; '
                  'generic O0/O2/native O2, GC/no-GC. Fresh slices have 4096 explicit literal '
                  'elements; fixed arrays use `[T;4096]`. Constant-length kernels ignore `n`; '
                  'the runtime-bound kernels and library control exercise all requested lengths.', '']
        negative = directory/'negative-control.json'
        if negative.exists():
            value = json.loads(negative.read_text())
            lines += [f'Wrong-field negative control: exit `{value["exit"]}`; '
                      f'`{value["stderr"].strip()}`.', '']
        lines += ['| Build | TN function | Enabled loops | Vector f32 add/mul | Vector f64 add/mul | i32 vector load/store | memcpy | Scalar barriers | Raw external/internal range calls |',
                  '|---|---|---|---|---|---|---:|---:|---|']
        for key, records in manifest['evidence'].items():
            for name, ev in records.items():
                lines.append(f'| {key} | {name} | {ev["enabled_loops"]} | '
                             f'{ev["vector_fadd_f32"]}/{ev["vector_fmul_f32"]} | '
                             f'{ev["vector_fadd_f64"]}/{ev["vector_fmul_f64"]} | '
                             f'{ev["vector_i32_loads"]}/{ev["vector_i32_stores"]} | '
                             f'{ev["memcpy_calls"]} | {ev["scalar_barriers"]} | '
                             f'{ev["external_range_calls_raw"]}/{ev["internal_simd_range_calls_raw"]} |')
        lines += ['', 'Vector counts describe the optimized function; copy loops may become '
                  '`llvm.memcpy` instead of explicit vector loads. Raw/optimized IR and actual '
                  'TN executables are retained; native-data assembly is retained separately. '
                  'Duplicate generated-kernel assembly was omitted for the corrected candidate '
                  'per parent instruction. Initialization and audit loops also appear in '
                  'metadata, so the complete per-function gate list is shown.', '']
        allocation_path = directory/'allocation-diagnostics.json'
        if allocation_path.exists():
            rows = json.loads(allocation_path.read_text())
            lines += [f'**{len(rows)} separate allocation-counter executions**.', '',
                      '| Build | Factory n × rounds | Allocations | Frees |',
                      '|---|---:|---:|---:|']
            for row in rows:
                if row['suite'] == 'native' and row['kind'] == 10 and row['n'] == 4096:
                    lines.append(f'| {row["binary"]} | {row["n"]} × {row["rounds"]} | '
                                 f'{row["allocs"]} | {row["frees"]} |')
            lines.append('')
    summary = out/'summary.json'
    if summary.exists():
        data = json.loads(summary.read_text())
        lines += ['## Paired performance', '',
                  f'**{data["sample_count"]} stock samples**; {data["repeat"]} samples per '
                  'compiler per case, serial alternating AB/BA (consecutive ABBA blocks), '
                  'two warmups each. Timing starts only after parent clearance and requires '
                  'the final candidate pin plus successful production vector/guard/count checks.', '',
                  '**Integer copy is functional/IR-only.** Its retained paired samples are '
                  'excluded from this performance table: overwriting an invariant bulk copy '
                  'can allow hoisting, and outer-R scaling has not been established. '
                  'A memcpy in the function alone does not establish copy throughput.', '',
                  '| Suite | Profile | Memory | Kernel | Baseline ms | Candidate ms | Speedup |',
                  '|---|---|---|---|---:|---:|---:|']
        for row in data['rows']:
            if row['name'] == 'integer_copy':
                continue
            lines.append(f'| {row["suite"]} | {row["profile"]} | {row["mode"]} | {row["name"]} | '
                         f'{row["baseline"]["median_ms"]:.4f} | '
                         f'{row["candidate"]["median_ms"]:.4f} | {row["speedup"]:.3f}× |')
    else:
        lines += ['**No performance samples have been collected for this evidence directory.** '
                  'Functional execution logs include clock fields which are not benchmark samples. '
                  'Preliminary candidate pins do not establish final performance.', '']
    args.report.write_text('\n'.join(lines) + '\n', encoding='utf-8')
    print(args.report.resolve())


if __name__ == '__main__':
    main()
