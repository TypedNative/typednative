"""Exploratory 32-KiB policy probe, reusing unchanged measured System sources."""
import argparse
import json
import statistics
from pathlib import Path

import run

THRESHOLD_PIN = '3a7f6206914f999cc9c730c05c7fcdbe1d2c109bf389797fab8882939e79dce0'
SIZES = (32, 512, 1024, 2048, 4096)


def measure(args):
    if not args.timings_cleared:
        raise SystemExit('Exploratory timings require parent clearance and no competing heavy jobs.')
    m = run.load(args.out)
    if m['origins']['candidate']['sha256'] != THRESHOLD_PIN:
        raise RuntimeError('Expected the authorized preliminary threshold pin')
    proof = json.loads((args.out / 'verification.json').read_text(encoding='utf-8'))
    manifest_hash = run.sha(args.out / 'manifest.json')
    if proof['manifest_sha256'] != manifest_hash:
        raise RuntimeError('Functional proof does not match compiler/source manifest')
    raw = args.out / 'threshold-samples.jsonl'
    if raw.exists():
        raise SystemExit('Preserve the existing single exploratory trial.')
    provenance = {'status': 'exploratory, not final delivery',
                  'manifest_sha256': manifest_hash, 'wrapper_sha256': run.sha(__file__),
                  'candidate_sha256': THRESHOLD_PIN, 'sizes': SIZES,
                  'blocks': 16, 'samples_per_arm': 32, 'rounds': 128,
                  'host_note': 'Parent reported targeted tests green and no competing parent heavy jobs; background browser/system activity not excluded.'}
    (args.out / 'threshold-provenance.json').write_text(json.dumps(provenance, indent=2), encoding='utf-8')
    summary = []
    with raw.open('x', encoding='utf-8') as stream:
        for n in SIZES:
            for policy in ('system_growth', 'system_exact'):
                records = []
                for block in range(16):
                    for slot, arm in enumerate('ABBA'):
                        tag = f'{"baseline" if arm == "A" else "candidate"}-{policy}-no_gc-stock'
                        row = run.execute(args.out, tag, m['bins'][tag], n, 128, timing=True,
                                          suffix=f'-threshold-b{block}-s{slot}')
                        if row['ns'] <= 0:
                            raise RuntimeError('Zero duration')
                        record = {'policy': policy, 'arm': arm, 'n': n, 'rounds': 128,
                                  'block': block, 'slot': slot, 'tag': tag, **row}
                        stream.write(json.dumps(record) + '\n'); stream.flush()
                        records.append(record)
                a = statistics.median(r['ns'] for r in records if r['arm'] == 'A')
                b = statistics.median(r['ns'] for r in records if r['arm'] == 'B')
                block_ratios = []
                for block in range(16):
                    means = [statistics.mean(r['ns'] for r in records if r['block'] == block and r['arm'] == arm)
                             for arm in 'AB']
                    block_ratios.append(means[0] / means[1])
                result = {'n': n, 'policy': policy, 'samples_per_arm': 32,
                          'baseline_median_ns': a, 'candidate_median_ns': b,
                          'A_over_B': a / b, 'block_ratio_min': min(block_ratios),
                          'block_ratio_max': max(block_ratios)}
                summary.append(result)
                print(f'EXPLORATORY N={n} {policy}: baseline={a/1e6:.5f}ms candidate={b/1e6:.5f}ms A/B={a/b:.4f}', flush=True)
    run.load(args.out)
    (args.out / 'threshold-summary.json').write_text(json.dumps(summary, indent=2), encoding='utf-8')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('stage', choices=['build', 'measure'])
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--baseline', type=Path, default=run.ROOT / 'reports/no-gc-allocators/tn-baseline.exe')
    parser.add_argument('--candidate', type=Path, default=run.ROOT / 'reports/no-gc-allocators/tn-threshold.exe')
    parser.add_argument('--compiler-ready', action='store_true')
    parser.add_argument('--timings-cleared', action='store_true')
    args = parser.parse_args()
    args.out = args.out.resolve(); args.baseline = args.baseline.resolve(); args.candidate = args.candidate.resolve()
    args.gc = False
    if args.stage == 'build':
        if run.sha(args.candidate) != THRESHOLD_PIN:
            raise SystemExit('Candidate is not the authorized threshold pin')
        # Restrict the reused builder in memory; never modify its source or fixtures.
        run.POLICIES = ('system_growth', 'system_exact')
        run.build(args)
        run.verify(args)
    else:
        measure(args)
