"""Collect full counted frames with clocks disabled; no builds or timings."""
import argparse
import json
from pathlib import Path

from run import HERE, execute, load, sha


def collect(out):
    manifest = load(out)
    proof = json.loads((out / 'verification.json').read_text(encoding='utf-8'))
    manifest_hash = sha(out / 'manifest.json')
    if proof['manifest_sha256'] != manifest_hash:
        raise RuntimeError('Manifest does not match functional verification')
    result = out / 'counters-preclearance.json'
    if result.exists():
        raise SystemExit('Counter evidence already exists; preserve it.')
    records = []
    for tag, info in manifest['bins'].items():
        if info['counted']:
            for n in (32, 512, 4096):
                row = execute(out, tag, info, n, 128, suffix='-preclearance-counters')
                records.append({'tag': tag, 'n': n, 'rounds': 128, **row})
    load(out)
    result.write_text(json.dumps({'manifest_sha256': manifest_hash,
                                 'collector_sha256': sha(__file__),
                                 'clocks_enabled': False, 'records': records}, indent=2), encoding='utf-8')
    print(f'Collected {len(records)} full counted runs; clocks disabled; no-GC lifecycles balanced.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    collect(parser.parse_args().out.resolve())
