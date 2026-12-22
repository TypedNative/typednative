"""Recompute descriptive tables from retained observations; executes no binaries."""
import json
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent


def table(directory, cli=False):
    directory = HERE / 'target' / directory
    rows = json.loads((directory / ('samples.json' if cli else 'timing/samples.json')).read_text())
    keys = ('case',) if cli else ('family', 'kind', 'memory')
    groups = list(dict.fromkeys(tuple(r[k] for k in keys) for r in rows))
    lines = ['| Case | Old ms | New ms | Old/new | Favorable blocks | Block ratio range |',
             '|---|---:|---:|---:|---:|---:|']
    for group in groups:
        subset = [r for r in rows if tuple(r[k] for k in keys) == group]
        values = {arm: median(r['ns'] for r in subset if r['arm'] == arm) for arm in ('old', 'new')}
        blocks = [median(r['ns'] for r in subset if r['block'] == b and r['arm'] == 'old') /
                  median(r['ns'] for r in subset if r['block'] == b and r['arm'] == 'new') for b in range(8)]
        lines.append(f"| {' / '.join(group)} | {values['old']/1e6:.3f} | {values['new']/1e6:.3f} | "
                     f"{values['old']/values['new']:.3f} | {sum(x > 1 for x in blocks)}/8 | {min(blocks):.3f}–{max(blocks):.3f} |")
    return '\n'.join(lines)


if __name__ == '__main__':
    for name, cli in (('first', False), ('cli', True), ('delivery', False), ('delivery_cli', True)):
        print('\n' + name + '\n\n' + table(name, cli))
