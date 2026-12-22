"""Data-only reconciliation and tables; never imports runners or runs processes."""
from pathlib import Path
import collections
import hashlib
import itertools
import json
import math
import re
import statistics
import struct

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
PREP = HERE / 'target/prepared'
CLI = HERE / 'target/cli'
LONG = HERE / 'target/long'
CASES = ('small_f32', 'chain_f64', 'bits_u64', 'repeated', 'nohelper')
MEMORY = ('gc', 'no_gc')
ARMS = ('old', 'new')


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def load(path):
    return json.loads(Path(path).read_text(encoding='utf-8-sig'))


def frozen(mapping):
    for name, expected in mapping.items():
        require(sha(name) == expected, f'Frozen hash mismatch: {name}')


def logged(path, expected=0):
    path = Path(path)
    require(Path(str(path) + '.exit').read_text().strip() == str(expected), f'Exit mismatch: {path}')
    return path.read_text(encoding='utf-8').replace('\r', '')


def text_section(path):
    data = Path(path).read_bytes()
    require(data[:2] == b'MZ', f'Not PE: {path}')
    pe = struct.unpack_from('<I', data, 0x3c)[0]
    require(data[pe:pe+4] == b'PE\0\0', 'Invalid PE')
    count = struct.unpack_from('<H', data, pe+6)[0]
    opt = struct.unpack_from('<H', data, pe+20)[0]
    sections = []
    for i in range(count):
        at = pe+24+opt+40*i
        if data[at:at+8].rstrip(b'\0') == b'.text':
            virtual = struct.unpack_from('<I', data, at+8)[0]
            size, offset = struct.unpack_from('<II', data, at+16)
            require(offset+size <= len(data), 'Truncated .text')
            sections.append(dict(virtual_size=virtual, raw_size=size,
                sha256=hashlib.sha256(data[offset:offset+size]).hexdigest()))
    require(len(sections) == 1, 'Expected one .text')
    return sections[0]


def balanced(row):
    block, position = row['block'], row['position']
    require(block in range(8) and position in range(4), 'Invalid sample slot')
    order = ('old', 'new', 'new', 'old') if block % 2 == 0 else ('new', 'old', 'old', 'new')
    require(row['arm'] == order[position], 'ABBA/BAAB order mismatch')


def stats(rows):
    med = {a: statistics.median(r['ns'] for r in rows if r['arm'] == a) for a in ARMS}
    blocks = []
    for block in range(8):
        by_arm = {a: [r['ns'] for r in rows if r['block'] == block and r['arm'] == a] for a in ARMS}
        require(all(len(v) == 2 for v in by_arm.values()), 'Incomplete block')
        blocks.append(statistics.median(by_arm['old']) / statistics.median(by_arm['new']))
    return dict(old_ns=med['old'], new_ns=med['new'], ratio=med['old']/med['new'],
        new_cost_percent=(med['new']/med['old']-1)*100,
        block_ratios=blocks, favorable_blocks=sum(v > 1 for v in blocks))


def reconcile_summary(producer, computed):
    for name in ('old_ns', 'new_ns', 'ratio'):
        require(math.isclose(producer[name], computed[name], rel_tol=1e-12), f'Summary mismatch: {name}')
    require(producer['favorable_blocks'] == computed['favorable_blocks'], 'Favorability mismatch')
    require(len(producer['block_ratios']) == 8 and all(math.isclose(a,b,rel_tol=1e-12)
        for a,b in zip(producer['block_ratios'],computed['block_ratios'])), 'Block medians mismatch')
    if 'new_cost_percent' in producer:
        require(math.isclose(producer['new_cost_percent'], computed['new_cost_percent'], abs_tol=1e-10), 'CLI cost mismatch')


def native(directory, rounds):
    rows = load(directory/'timing/samples.json')
    summaries = load(directory/'timing/summary.json')
    slots = collections.Counter()
    for r in rows:
        balanced(r)
        require(r['case'] in CASES and r['memory'] in MEMORY, 'Unexpected native case')
        require(r['key'] == f"{r['case']}-O2-{r['memory']}-{r['arm']}", 'Native binary mismatch')
        require(r['n'] == 4097 and r['rounds'] == rounds and r['visits'] == rounds, 'Workload/round audit mismatch')
        require(r['fields'] == 8198 and r['ns'] > 0, 'Timed field/clock mismatch')
        tag = f"{r['case']}-{r['memory']}-b{r['block']}-p{r['position']}"
        path = directory/'timing'/(tag+'.log')
        require(Path(r['log']).resolve() == path.resolve(), 'Native log path mismatch')
        match = re.fullmatch(r'ns=(\d+) fields=(\d+) rounds=(\d+)\s*', logged(path))
        require(match is not None and tuple(map(int,match.groups())) == (r['ns'],8198,rounds), 'Native log differs from sample')
        slots[(r['case'],r['memory'],r['block'],r['position'])] += 1
    require(slots == collections.Counter({s:1 for s in itertools.product(CASES,MEMORY,range(8),range(4))}), 'Native sample matrix differs from 320')
    seen, table = collections.Counter(), []
    for s in summaries:
        case, memory = s['case'],s['memory'];seen[(case,memory)] += 1
        computed = stats([r for r in rows if r['case'] == case and r['memory'] == memory])
        reconcile_summary(s,computed)
        table.append(dict(case=case,memory=memory,attribution='A/A' if case in ('repeated','nohelper') else 'old/new',**computed))
    require(seen == collections.Counter({s:1 for s in itertools.product(CASES,MEMORY)}), 'Native summaries differ from ten')
    return dict(samples=len(rows),rounds=rounds,n=4097,full_field_comparisons=8198*len(rows),table=table)


def compiler_cli():
    m = load(CLI/'manifest.json');frozen(m['hashes'])
    rows,warmups,summaries = (load(CLI/(name+'.json')) for name in ('samples','warmups','summary'))
    slots,warm = collections.Counter(),collections.Counter();modules={c:set() for c in CASES}
    for is_warm, records in ((False,rows),(True,warmups)):
        for r in records:
            case,arm = r['case'],r['arm']
            require(case in CASES and arm in ARMS and r['code'] == 0 and r['ns'] > 0,'Invalid CLI row')
            if is_warm:
                warm[(case,arm)] += 1;tag=f'{case}-warm-{arm}'
            else:
                balanced(r);slots[(case,r['block'],r['position'])] += 1
                tag=f"{case}-b{r['block']}-p{r['position']}"
            for stream,suffix in (('stdout','.out'),('stderr','.err')):
                path=CLI/(tag+suffix)
                require(Path(r[stream]).resolve()==path.resolve() and sha(path)==r[stream+'_sha256'],'CLI stream mismatch')
            data=Path(r['stdout']).read_bytes().replace(b'\r\n',b'\n')
            require(b'; ModuleID' in data,'CLI module absent')
            modules[case].add(hashlib.sha256(data[data.index(b'; ModuleID'):]).hexdigest())
    require(slots==collections.Counter({s:1 for s in itertools.product(CASES,range(8),range(4))}),'CLI samples differ from 160')
    require(warm==collections.Counter({s:1 for s in itertools.product(CASES,ARMS)}),'CLI warmups differ from ten')
    require(all(len(modules[c])==1 for c in ('repeated','nohelper')),'CLI unchanged control differs')
    seen,table=collections.Counter(),[]
    for s in summaries:
        case=s['case'];seen[case]+=1;computed=stats([r for r in rows if r['case']==case])
        reconcile_summary(s,computed);table.append(dict(case=case,**computed))
    require(seen==collections.Counter({c:1 for c in CASES}),'CLI summaries differ from five')
    return dict(samples=160,warmups=10,verified_stream_hashes=340,table=table)


def main():
    m=load(PREP/'manifest.json');lm=load(LONG/'manifest.json');frozen(m['hashes']);frozen(lm['hashes'])
    frozen(load(PREP/'freeze.json')['hashes'])
    require(lm['bins']==m['bins'] and lm['checks']==m['checks'],'Supplement changed prepared binaries or functional cohort')
    require(lm['measurement']['n']==4097 and lm['measurement']['rounds']==4096,'Supplement workload differs')
    require(Path(lm['measurement']['origin_manifest']).resolve()==(PREP/'manifest.json').resolve(),'Supplement origin differs')
    expected=set(itertools.product(CASES,('O0','O2'),MEMORY,ARMS))
    require(set(m['bins'])=={'-'.join(s) for s in expected},'Prepared build matrix differs from 40')
    expected_checks=[]
    for key,b in m['bins'].items():
        require(sha(b['exe'])==b['sha256'],'Prepared binary changed')
        ll=PREP/(key+'.ll');require(sha(ll)==b['ir_sha256'],'Raw LLVM changed')
        require(text_section(b['exe'])==b['text'],'PE .text differs from preparation record')
        if b['opt']=='O2':require(sha(PREP/(key+'-optimized.ll'))==b['optimized_sha256'],'Optimized LLVM changed')
        for n in (0,1,17,257):
            require(logged(PREP/f'{key}-check-{n}.log')==f'ns=0 fields={2*(n+2)} rounds=3\n','Functional log mismatch')
            expected_checks.append(dict(key=key,n=n,rounds=3,ns=0,fields=2*(n+2),visits=3))
        require(logged(PREP/(key+'-mutation.log'),75).strip()=='field mismatch 1','Corruption control mismatch')
    canonical=lambda rows:collections.Counter(json.dumps(r,sort_keys=True) for r in rows)
    require(canonical(expected_checks)==canonical(m['checks']) and m['negative']==40,'Functional matrix mismatch')
    sizes=[]
    for case,memory in itertools.product(CASES,MEMORY):
        old,new=(m['bins'][f'{case}-O2-{memory}-{arm}'] for arm in ARMS)
        same=old['text']==new['text']
        if case in ('repeated','nohelper'):require(same,'A/A control changed')
        sizes.append(dict(case=case,memory=memory,old_virtual=old['text']['virtual_size'],new_virtual=new['text']['virtual_size'],
            virtual_saved=old['text']['virtual_size']-new['text']['virtual_size'],old_raw=old['text']['raw_size'],new_raw=new['text']['raw_size'],
            raw_saved=old['text']['raw_size']-new['text']['raw_size'],old_residual=len(old['surviving_helpers']),new_residual=len(new['surviving_helpers']),
            internalized=new['internalized'],exact_text=same))
    report=dict(status='PASS',pins={arm:m['hashes'][str(ROOT/f'reports/call-specialization/tn-{pin}.exe')]
        for arm,pin in [('old','baseline'),('new','candidate')]},preparation=dict(builds=40,positives=160,mutations=40,
        field_comparisons=sum(r['fields'] for r in m['checks']),optimized_cfg_modules=20),code_size=sizes,
        short=native(PREP,32),long=native(LONG,4096),cli=compiler_cli(),
        conclusion='Adopt only the bounded linkage rule for measured code-size reduction; no consistent execution-throughput gain established.',
        limitations=['Final-field audits do not independently prove arithmetic in every round; barrier counts and optimized CFG supplement them.',
                    'All timed fields and input/tail sentinels are checked after the clock. No runtime allocation counters are enabled.',
                    'Long clocks are longer but several bitwise/f32 observations remain milliseconds and block directions are mixed.',
                    'CLI costs concern debug-compiler emission, not release-compiler performance.',
                    'This is offline author reconciliation; the independent reviewer reconciles separately.'])
    paths=[PREP/'manifest.json',PREP/'freeze.json',LONG/'manifest.json',HERE/'long.py',CLI/'manifest.json',Path(__file__)]
    paths.extend(d/f'{name}.json' for d in (PREP/'timing',LONG/'timing',CLI) for name in ('samples','summary'))
    paths.append(CLI/'warmups.json')
    report['artifact_hashes']={str(p.relative_to(ROOT)):sha(p) for p in paths}
    output=HERE/'target/report.json';output.write_text(json.dumps(report,indent=2),encoding='utf-8')
    write_results(report)
    print('PASS offline reconciliation: preparation40/160/40, short320, long320, CLI160+10; wrote RESULTS.md and target/report.json')


def write_results(r):
    lines=['# Bounded small-call linkage results','',
        '**Recommendation:** adopt the measured bounded linkage rule for code-size reduction. Do not claim a consistent execution-throughput improvement or broaden the admission/cost limits from these results.','',
        'Offline reconciliation passed. Compiler/source changes are outside this benchmark. The independently reviewed production rule changes linkage only; no TypedNative clones, forced inline hints or FP reassociation were added.','',
        f"Baseline `{r['pins']['old']}`; candidate `{r['pins']['new']}`. Both are debug compiler pins. All native cohorts use the same forty frozen prepared stock binaries.",'',
        '## Correctness and retained evidence','',
        '- Preparation: 40 bins (five cases × O0/O2 × GC/noGC × old/new), 160 positive executions, 40 balanced corruption controls rejected with exit 75, and 22,640 full-field comparisons.',
        '- Twenty optimized LLVM modules retain timed work, both opaque bound dependencies and a round barrier between clocks (recorded in preparation manifests).',
        '- Every timed execution audits all 8,198 input/output fields and both untouched tail elements after the clock; C also checks the exact round-barrier count. Final fields alone cannot prove every idempotent overwrite round.',
        '- The original failed preparation remains in `target/first` and `reports/call-specialization/bench-prepare.log`: the harness initially failed to recognize quoted O0 readable helper names. The parser-only fix preceded the successful native and CLI freeze; no compiler workaround was made.',
        '- `target/prepared/freeze.json` preserves manifests and logs. Frozen `README.md`, `run.py`, `cli.py`, `support.c`, generated sources, pins, executables and recorded IR were not edited for this report.','',
        '## Code size','',
        'PE `.text` values below were decoded from the binaries and reconciled against the preparation records. Virtual size captures actual section content; raw size includes file-alignment padding. Each helper was already inlined into the hot loop by O2; the removed bytes belong to residual definitions, not fewer operations in that loop.','',
        '| Case | Mode | Virtual old → new | Saved | Raw old → new | Saved | Residual helpers old → new |',
        '|---|---|---:|---:|---:|---:|---:|']
    for s in r['code_size']:
        lines.append(f"| {s['case']} | {s['memory']} | {s['old_virtual']} → {s['new_virtual']} | {s['virtual_saved']} | {s['old_raw']} → {s['new_raw']} | {s['raw_saved']} | {s['old_residual']} → {s['new_residual']} |")
    lines += ['', 'Both `repeated` and `nohelper` have exact old/new `.text` equality in GC and noGC. Those four comparisons are A/A controls; their timing changes are not attributed to internalization.','',
        '## Supplementary long execution cohort','',
        'The first 32-round observations were sometimes only tens of microseconds, with large movements even in identical-code controls. They are retained below. The supplementary cohort increased only the opaque runtime round input to 4096 (128× more rounds); n remains 4097. `long.py` copied the prepared manifest, added its own and origin-manifest hashes, and called the frozen runner with the very same executable paths and hashes. No binary/source rebuild or short-result replacement occurred.','',
        'Each cohort has ten case/memory groups, eight alternating ABBA/BAAB blocks, two observations per arm per block: 320 samples. Ratios are old/new pooled medians; favorable blocks compare the two per-arm medians inside each block. A ratio above one favors the candidate.','',
        '| Case | Mode | Old median ms | New median ms | Old/new | Favorable blocks |',
        '|---|---|---:|---:|---:|---:|']
    for s in r['long']['table']:
        lines.append(f"| {s['case']} | {s['memory']} | {s['old_ns']/1e6:.5f} | {s['new_ns']/1e6:.5f} | {s['ratio']:.6f} | {s['favorable_blocks']}/8 |")
    lines += ['', 'Directions remain mixed across blocks. For example, f32 GC has a 1.062× pooled ratio but only 5/8 favorable blocks, while the identical nohelper GC control has a 1.031× ratio and 4/8 favorable blocks. The long cohort does not establish a consistent throughput win; no material optimization-specific execution regression was isolated.','',
        '## Original short cohort — retained','',
        '| Case | Mode | Old median µs | New median µs | Old/new | Favorable blocks |',
        '|---|---|---:|---:|---:|---:|']
    for s in r['short']['table']:
        lines.append(f"| {s['case']} | {s['memory']} | {s['old_ns']/1e3:.2f} | {s['new_ns']/1e3:.2f} | {s['ratio']:.6f} | {s['favorable_blocks']}/8 |")
    lines += ['', 'The nohelper A/A GC/noGC ratios are 0.896926/0.767389; repeated A/A ratios are 0.770925/0.817523. These apparent losses are retained as evidence of the short-cohort noise, not a causal regression claim.','',
        '## Compiler CLI cost','',
        'Separate debug-compiler `check -O2 --emit-mir --emit-llvm` cohort: five same-source cases, 160 observations plus ten warmups. Times include process startup and emission. Positive cost means slower candidate compilation. The repeated/nohelper LLVM control modules match exactly after CRLF normalization.','',
        '| Case | Old median ms | New median ms | New cost | Favorable blocks |',
        '|---|---:|---:|---:|---:|']
    for s in r['cli']['table']:
        lines.append(f"| {s['case']} | {s['old_ns']/1e6:.5f} | {s['new_ns']/1e6:.5f} | {s['new_cost_percent']:+.2f}% | {s['favorable_blocks']}/8 |")
    lines += ['', 'All costs and mixed block directions are retained. The f64 sequence costs +2.21%; the unchanged repeated-call control also costs +2.20%. Negative pooled costs in other cases are not evidence of a general compiler speedup. No release-compiler cost claim is made.','',
        '## Replay and reporting','',
        'The recorded long-cohort invocation was:', '', '```powershell',
        'python -B projects/performance/small_calls/long.py', '```', '',
        'The wrapper refuses to overwrite `target/long`. Any future replay requires a separate output directory in a copied wrapper, leaving this wrapper, frozen inputs and retained observations intact. Run measurements serially only after gates/preparation/audits are complete and the coordinator releases timing. No additional measurements are required for this report.','',
        'Recompute tables from the existing artifacts without importing a runner, compiling or executing a binary:', '',
        '```powershell', 'python -B projects/performance/small_calls/report.py', '```', '',
        'The data-only script checks input/binary/IR/log hashes and logs, matrix completeness, ABBA/BAAB order, exact field and round counts, PE controls, CLI stream hashes, pooled medians and all eight block ratios. It writes `target/report.json` (full numeric values and artifact hashes) and this file. An independent reviewer reconciles separately.','']
    (HERE/'RESULTS.md').write_text('\n'.join(lines),encoding='utf-8')


if __name__ == '__main__':
    main()
