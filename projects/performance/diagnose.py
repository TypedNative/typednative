#!/usr/bin/env python3
"""Separate Windows/single-mutator runtime observer; never headline timings."""
import argparse
import json
import re
from pathlib import Path
import statistics
import sys
from types import SimpleNamespace

from run import HERE, ROOT, cases, command, environment, parse, validate, percentile
sys.path.insert(0, str(ROOT/'scripts'))
from bench_ecs_memory import diagnostics_runtimes, once, validate_diag


def observer(source, mode):
    declarations = '''
/* Independent diagnostic domains, indexed by payload size; 1025 = larger. */
static uint64_t perf_gc_sizes[1026], perf_system_sizes[1026];
static uint64_t perf_pauses[10000], perf_pause_count;
static void perf_hist_report(void);
'''
    source=once(source,'static void ecs_diag_report(void);','static void ecs_diag_report(void);'+declarations)
    source=once(source,'    atexit(ecs_diag_report);','    atexit(ecs_diag_report);\n    atexit(perf_hist_report);')
    source=once(source,'ecs_stats.gc_allocs++;','ecs_stats.gc_allocs++; perf_gc_sizes[size<=1024?size:1025]++;')
    source=once(source,'ecs_stats.system_allocs++;','ecs_stats.system_allocs++; perf_system_sizes[n<=1024?n:1025]++;')
    source=once(source,'    uint64_t ecs_elapsed = ecs_clock_ns() - ecs_started;',
                '    uint64_t ecs_elapsed = ecs_clock_ns() - ecs_started;\n'
                '    if (perf_pause_count < 10000) perf_pauses[perf_pause_count++] = ecs_elapsed;')
    if mode=='gc':
        source=once(source,'    uint64_t collections, collection_ns, max_collection_ns;',
                    '    uint64_t index_ns, mark_ns, sweep_ns;\n    uint64_t collections, collection_ns, max_collection_ns;')
        source=once(source,'static void tn_gc_mark_and_sweep(void) {',
                    'static void tn_gc_mark_and_sweep(void) {\n    uint64_t perf_index_start = ecs_clock_ns();')
        source=once(source,'    tn_gc_thread* self = tn_gc_self;\n    char local;',
                    '    ecs_stats.index_ns += ecs_clock_ns()-perf_index_start;\n'
                    '    uint64_t perf_mark_start=ecs_clock_ns();\n    tn_gc_thread* self = tn_gc_self;\n    char local;')
        source=once(source,'    tn_gc_drain();\n    tn_gcobj** link',
                    '    tn_gc_drain();\n    ecs_stats.mark_ns += ecs_clock_ns()-perf_mark_start;\n'
                    '    uint64_t perf_sweep_start=ecs_clock_ns();\n    tn_gcobj** link')
        source=once(source,'    free(tn_gc_index);\n    tn_gc_index = 0;',
                    '    free(tn_gc_index);\n    ecs_stats.sweep_ns += ecs_clock_ns()-perf_sweep_start;\n    tn_gc_index = 0;')
        source=once(source,'    FIELD(collections); FIELD(collection_ns); FIELD(max_collection_ns);',
                    '    FIELD(index_ns); FIELD(mark_ns); FIELD(sweep_ns);\n    FIELD(collections); FIELD(collection_ns); FIELD(max_collection_ns);')
    return source+'''
static void perf_hist_report(void) {
 for (size_t i=0;i<1026;i++) {
  if(perf_gc_sizes[i]) printf("hist_gc size=%zu count=%llu\\n",i,(unsigned long long)perf_gc_sizes[i]);
  if(perf_system_sizes[i]) printf("hist_system size=%zu count=%llu\\n",i,(unsigned long long)perf_system_sizes[i]);
 }
 for(uint64_t i=0;i<perf_pause_count;i++) printf("pause_ns=%llu\\n",(unsigned long long)perf_pauses[i]);
}
'''


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--tn',type=Path,default=ROOT/'reports/ecs-implementation/tn-final.exe')
    parser.add_argument('--cargo-target',type=Path,default=ROOT/'target/final-gates')
    parser.add_argument('--out',type=Path,default=HERE/'target/diagnostics')
    args=parser.parse_args();args.tn=args.tn.resolve();args.cargo_target=args.cargo_target.resolve()
    out=args.out.resolve();out.mkdir(parents=True,exist_ok=True)
    # Reuse the existing, domain-reconciled observer on generated runtime copies.
    diagnostics_runtimes(SimpleNamespace(cargo_target=args.cargo_target),out)
    for mode in ('gc','no_gc'):
        src=out/f'observer_{mode}.c'
        src.write_text(observer((out/f'runtime_diag_{mode}.c').read_text(encoding='utf-8'),mode),encoding='utf-8')
        command(['clang','-O2','-c',src,'-o',out/f'observer_{mode}.obj'],out/f'observer_{mode}-build.log')
    support=out/'support.obj'
    command(['clang','-O2','-D_CRT_SECURE_NO_WARNINGS','-c',HERE/'support.c','-o',support])
    binaries={}
    for mode,source in [('gc','bench'),('no_gc','bench'),('gc','graph')]:
        key=mode+'_'+source
        cmd=[args.tn,'build','-O2','--emit-llvm',HERE/f'{source}.tn','--link',support,'-o',out/f'stock_{key}.exe']
        if mode=='no_gc':cmd.append('--no-gc')
        ir=command(cmd,out/f'ir_{key}.log');ll=out/f'{key}.ll';ll.write_text(ir,encoding='utf-8')
        exe=out/f'observed_{key}.exe'
        command(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-Wno-override-module',ll,out/f'observer_{mode}.obj',support,'-o',exe])
        binaries[key]=exe
    # Establish layout independently of allocation counts; do not infer a type
    # solely because one histogram bucket happens to have a convenient size.
    layout=out/'layout.tn'
    layout.write_text('''import alloc.array;
struct OwnedRecord {buffer:array.Array<u64>, count:usize,}
function main():void {
 print("array_handle_bytes=");println(array.Array<u64>.size_of());
 print("owned_record_bytes=");println(OwnedRecord.size_of());
}
''',encoding='utf-8')
    command([args.tn,'build','-O2',layout,'-o',out/'layout.exe'])
    layout_output=command([out/'layout.exe']);(out/'layout.log').write_text(layout_output)
    sizes=dict(line.split('=') for line in layout_output.splitlines())
    sizes={k:int(v) for k,v in sizes.items()}
    ir=(out/'gc_bench.ll').read_text(encoding='utf-8')
    linkage=re.search(r'DISubprogram\(name: "factory", linkageName: "([^"]+)"',ir).group(1)
    factory_body=re.search(r'define[^\n]*@'+linkage+r'\([^\n]*\n(.*?)\n}',ir,re.S).group(1)
    assert f'@tn_alloc(i64 {sizes["array_handle_bytes"]},' in factory_body
    (out/'factory-ir.txt').write_text(factory_body,encoding='utf-8')
    results={}
    selected=[c for c in cases() if c.kind in (12,15,16,17)]
    for c in selected:
        for mode in (('gc',) if c.kind==17 else ('gc','no_gc')):
            rows=[]
            for i in range(3):
                output=command([binaries[mode+('_graph' if c.kind==17 else '_bench')]],env=environment(c))
                (out/f'{c.name}_{mode}_{i}.log').write_text(output,encoding='utf-8')
                validate(c,parse(output))
                stats=json.loads(next(line[9:] for line in output.splitlines() if line.startswith('ecs_diag ')))
                validate_diag(stats,mode)
                hist={domain:{} for domain in ('gc','system')}
                pauses=[]
                for line in output.splitlines():
                    if line.startswith('hist_'):
                        domain,sz,count=line.split();hist[domain[5:]][int(sz[5:])]=int(count[6:])
                    elif line.startswith('pause_ns='):pauses.append(int(line[9:]))
                assert sum(hist['gc'].values())==stats['gc_allocs']
                assert sum(hist['system'].values())==stats['system_allocs']
                assert len(pauses)==stats['collections'] and sum(pauses)==stats['collection_ns']
                rows.append({'stats':stats,'histogram':hist,'pauses_ns':pauses,
                             'pause_p95_ms':percentile(pauses,.95)/1e6 if pauses else None})
            results[c.name+'_'+mode]=rows
            print(c.name,mode,'managed',rows[0]['stats']['gc_allocs'],'system',rows[0]['stats']['system_allocs'],
                  'collections',rows[0]['stats']['collections'],flush=True)
    data={'note':'Perturbing diagnostic runtime copies, Windows single mutator only. Histograms cover whole processes, not timed scopes. Size1025 aggregates larger blocks; pauses are observed synchronous collections, not stock latency.',
          'layouts':sizes,'factory_handle_allocation_verified_in_ir':True,'results':results}
    (out/'diagnostics.json').write_text(json.dumps(data,indent=2),encoding='utf-8')
    print('DONE: memory domains, size histograms and collection durations reconciled',flush=True)


if __name__=='__main__':main()
