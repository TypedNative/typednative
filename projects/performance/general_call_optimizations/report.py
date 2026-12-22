"""Recompute the readable tables from retained observations, never run binaries."""
from pathlib import Path
import json, statistics

HERE = Path(__file__).resolve().parent
native = json.loads((HERE / 'target/first/timing/samples.json').read_text(encoding='utf-8'))
cli = json.loads((HERE / 'target/cli/samples.json').read_text(encoding='utf-8'))


def stats(rows):
    med = {a: statistics.median(r['ns'] for r in rows if r['arm'] == a) for a in ('old', 'new')}
    blocks = []
    for b in range(8):
        x = {a: statistics.median(r['ns'] for r in rows if r['arm'] == a and r['block'] == b) for a in ('old', 'new')}
        blocks.append(x['old'] / x['new'])
    return med['old'] / med['new'], sum(x > 1 for x in blocks), min(blocks), max(blocks), med


lines = ['# Effects, bounds and helper-loop measurements', '',
         '2026-11-28; baseline33a61363 versus candidatefff5b420. Same TN sources;',
         'O2 emitted executables, independent C full-field oracle. Eight balanced',
         'ABBA/BAAB blocks,16 observations per arm per case. Ratio = old time/new time;',
         'greater than1 is favorable. Warmups/setup/reference/audit are not timed.', '',
         'Preparation:64 builds,272 functional cases,64 mutation rejections.',
         'Native:1024 checked observations. CLI:192 observations plus12 warmups.', '',
         '**Interpretation:** rw/views have byte-identical linked `.text` in all eight',
         'O2 old/new pairs. Their measured differences are A/A variation; no runtime',
         'gain or regression is attributed to the eliminated raw checks. Static and',
         'large dynamic helper cases gain; short and overlap fallback cases retain',
         'losses. Bounds and dynamic experiments stay opt-in. No ECS or C/Rust ranking.', '',
         '| Type | Family | Memory | n | Overlap | Old/new | Favorable blocks | Block range |',
         '|---|---|---|---:|---:|---:|---:|---:|']
groups = {}
for r in native:
    key = tuple(r[k] for k in ('kind', 'family', 'memory', 'n', 'overlap'))
    groups.setdefault(key, []).append(r)
for key, rows in groups.items():
    ratio, favorable, lo, hi, _ = stats(rows)
    lines.append('| ' + ' | '.join(map(str, key)) + f' | {ratio:.4f} | {favorable}/8 | {lo:.4f}–{hi:.4f} |')
lines += ['', '## Separate compiler emission cost', '',
          'Both compiler pins are debug builds; these are not release-compiler',
          'throughput numbers. CLI check emits MIR/LLVM without linking or running',
          'the application. Costs are retained, including unchanged-module controls.',
          'Default-off experiments are not promoted. The bounded static permission',
          'trades measured compile cost for native gains on its admitted family.', '',
          '| Case | Old ms | New ms | New time delta | Faster blocks |',
          '|---|---:|---:|---:|---:|']
for case in dict.fromkeys(r['case'] for r in cli):
    rows = [r for r in cli if r['case'] == case]
    ratio, favorable, _, _, med = stats(rows)
    lines.append(f"| {case} | {med['old']/1e6:.3f} | {med['new']/1e6:.3f} | {(1/ratio-1)*100:+.2f}% | {favorable}/8 |")
lines += ['', 'Control, dynamic_off and chain64 have exactly identical emitted LLVM',
          'modules across every old/new observation after explicit CRLF normalization.',
          'Static optimized CFG inspection retains vector work inside the timed',
          'round loop; some scalar tail work is legally hoisted. Field oracles alone',
          'do not establish repetition counts. Whole-PE packed opcode counts are',
          'excluded because support/runtime code also contains packed arithmetic.', '',
          'Raw manifests/logs/samples: `target/first` and `target/cli`.',
          'Independent artifact verification: `reports/effects-bounds-loops/independent_report.json`',
          'at the repository root; this verifies recorded artifacts, not a separate',
          'execution. Compiler/source/oracle hashes and all original failures remain.', '',
          'See [delivery](../../../docs/status/effects-bounds-loops-delivery.md).', '']
(HERE / 'RESULTS.md').write_text('\n'.join(lines), encoding='utf-8')
print('reported', len(groups), 'native groups', len({r['case'] for r in cli}), 'CLI groups')
