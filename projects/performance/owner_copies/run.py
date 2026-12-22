"""Measure residual owner copies without changing the production compiler."""
import argparse
import itertools
import json
import os
from pathlib import Path
import re
import statistics
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / 'owner_isolation'))
from run import command, sha  # noqa: E402

SIZES = (48, 128, 512, 4096, 16384)
FLAGS = ['-O2', '-ffp-contract=off', '-fno-slp-vectorize', '-Wno-override-module']
ORDERS = list(itertools.permutations(range(3)))


def oracle(n, rounds, padding):
    # Sum over all frames, including tag, payload and every inline padding word.
    return ((19 + 17*n + 13*padding)*rounds*(rounds-1)//2
            + rounds*(7 + 13*n*(n-1)//2 + 17*padding))


def source(size, counted):
    padding = (size-48)//8
    fields = f', pad:[u64;{padding}]' if padding else ''
    init = f', [frame*13+17;{padding}]' if padding else ''
    pad_address = 'address_of(out.pad)' if padding else '0'
    construct = f'Owner(rows,frame*19+7{init})'
    rows = '''let rows=array.Array<u64>.with_capacity(n);
 let i:usize=0;while(i<n){rows.push(frame*17+z(i)*13);i=i+1;}'''
    counts = 'import core.mem;\n' if counted else 'function no_count():u64{return 0;}\n'
    count, free = ('mem.alloc_count()', 'mem.free_count()') if counted else ('no_count()', 'no_count()')
    return counts + f'''import alloc.array;
extern(C) function abort():void;
extern(native) function or_init():void;
extern(native) function or_n():u64;
extern(native) function or_rounds():u64;
extern(native) function or_case():u64;
extern(native) function or_validate():u64;
extern(native) function or_now():u64;
extern(native) function cp_audit(p:usize,n:usize,pad:usize,k:usize,frame:u64,tag:u64):u64;
function check(ok:bool):void{{if(!ok){{abort();}}}}
function z(v:usize):u64{{return try try_cast<u64>(v) else {{abort();return 0;}};}}
trusted function u(v:u64):usize{{return try try_cast<usize>(v) else {{abort();return 0;}};}}
struct Owner {{rows:array.Array<u64>,tag:u64{fields},}}
function factory(n:usize,frame:u64):Owner{{
 {rows}
 return {construct};
}}
// Requires a fresh empty owner. Its padding/tag are initialized exactly once by caller.
function fill_payload(write out:Owner,n:usize,frame:u64):void{{
 let i:usize=0;while(i<n){{out.rows.push(frame*17+z(i)*13);i=i+1;}}
}}
// C borrows both buffers for this call only; no pointer escapes or is retained.
trusted function audit(read out:Owner,n:usize,frame:u64):u64{{
 check(size_of<Owner>()=={size} && out.rows.len()==n);
 let p:usize=0;if(n>0){{let view=out.rows.slice();p=address_of(view[0]);}}
 return cp_audit(p,n,{pad_address},{padding},frame,out.tag);
}}
trusted function independent():void{{
 let a=factory(17,5);let b=factory(1,9);
 check(audit(a,17,5)>0 && audit(b,1,9)>0);
}}
trusted function main():void{{
 or_init();if(or_validate()!=0){{independent();}}
 let n=u(or_n());let rounds=or_rounds();let policy=or_case();
 let sum:u64=0;let frame:u64=0;
 let ac={count};let fc={free};let start=or_now();
 if(policy==0){{while(frame<rounds){{{{let out=factory(n,frame);sum=sum+audit(out,n,frame);}}frame=frame+1;}}}}
 else if(policy==1){{while(frame<rounds){{{{{rows}let out={construct};sum=sum+audit(out,n,frame);}}frame=frame+1;}}}}
 else{{while(frame<rounds){{{{let rows=array.Array<u64>.with_capacity(n);let out={construct};fill_payload(write out,n,frame);sum=sum+audit(out,n,frame);}}frame=frame+1;}}}}
 let ns=or_now()-start;let allocs={count}-ac;let frees={free}-fc;
 print("ns=");print(ns);print(" checksum=");print(sum);print(" allocs=");print(allocs);print(" frees=");println(frees);
}}
'''


def execute(out, entry, n, rounds, policy, tag, timed=False, mutate=False):
    env = {**os.environ, 'OR_N': str(n), 'OR_ROUNDS': str(rounds), 'OR_CASE': str(policy),
           'OR_TIMING': str(int(timed)), 'OR_VERIFY': str(int(not timed)),
           'OR_MUTATE': str(int(mutate))}
    if not timed:
        env['TN_GC_THRESHOLD'] = '1'
    log = out / (tag + '.log')
    assert not log.exists(), log
    text = command([entry['exe']], log, env, 73 if mutate else 0)
    if mutate:
        assert 'field mismatch' in text
        return None
    matches = re.findall(r'^ns=(\d+) checksum=(\d+) allocs=(\d+) frees=(\d+)$', text, re.M)
    assert len(matches) == 1, text
    row = dict(zip(('ns', 'checksum', 'allocs', 'frees'), map(int, matches[0])))
    assert row['checksum'] == oracle(n, rounds, (entry['size']-48)//8), row
    assert (row['ns'] > 0) == timed
    if entry['kind'] == 'stock':
        assert row['allocs'] == row['frees'] == 0
    return row


def build(args):
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    compiler = args.compiler.resolve()
    assert sha(compiler) == '97fb01593033d28de3100ec1e35c09311336c26595e72ea8d9b07a3d0a692060'
    inputs = [HERE/'run.py', HERE/'support.c', HERE.parent/'owner_isolation/support.c',
              Path(command.__code__.co_filename).resolve(), HERE.parent/'owner_isolation/prepare.py']
    manifest = {'compiler': str(compiler), 'bins': {}, 'hashes': {str(p): sha(p) for p in [compiler, *inputs]}, 'checks': []}
    support = out/'support.c'
    support.write_bytes((inputs[2].read_text()+'\n'+inputs[1].read_text()).encode())
    obj = out/'support.o'
    command(['clang', '-O2', '-Wall', '-Wextra', '-Werror', '-D_CRT_SECURE_NO_WARNINGS', '-c', support, '-o', obj], out/'support-build.log')
    for p in (support, obj):manifest['hashes'][str(p)] = sha(p)
    for size in args.sizes:
        for mode in ('gc', 'no_gc'):
            for kind in ('stock', 'counted'):
                key = f's{size}-{mode}-{kind}'
                src = out/(key.replace('-', '_')+'.tn');src.write_bytes(source(size, kind=='counted').encode())
                exe = out/(key+'.exe');ll = out/(key+'.ll')
                env = {**os.environ, 'TN_INCR_DIR': str(out/(key+'-cache')), 'TN_RUNTIME_CACHE_DIR': str(out/(mode+'-'+kind+'-rt'))}
                cmd = [compiler, 'build', '--backend', 'llvm', '-O2', '--emit-llvm', src, '--link', obj, '-o', exe]
                if mode == 'no_gc':cmd.append('--no-gc')
                text = command(cmd, out/(key+'-build.log'), env);ll.write_bytes(text.encode())
                if kind == 'stock':assert '@tn_alloc_count(' not in text and '@tn_free_count(' not in text
                entry = {'exe': str(exe), 'size': size, 'mode': mode, 'kind': kind, 'ir': str(ll)}
                manifest['bins'][key] = entry
                for p in (src, exe, ll):manifest['hashes'][str(p)] = sha(p)
                for policy in range(3):
                    for n in (0, 1, 17):
                        row = execute(out, entry, n, 3, policy, f'verify-{key}-p{policy}-n{n}')
                        if kind == 'counted':
                            assert row['allocs'] == 3, (key, policy, n, row)
                            assert row['frees'] == (3 if mode=='no_gc' else 0), row
                        manifest['checks'].append({'key': key, 'policy': policy, 'n': n, **row})
                    if kind == 'stock':execute(out, entry, 17, 3, policy, f'negative-{key}-p{policy}', mutate=True)
                print('Verified', key, flush=True)
    (out/'manifest.json').write_text(json.dumps(manifest, indent=2))


def measure(args):
    out = args.out.resolve();m = json.loads((out/'manifest.json').read_text())
    assert all(sha(p)==h for p,h in m['hashes'].items())
    samples=[];summary=[]
    for size in args.sizes:
        for mode in ('gc', 'no_gc'):
            entry=m['bins'][f's{size}-{mode}-stock'];rounds=256
            for attempt in range(4):
                ns=[execute(out,entry,args.n,rounds,p,f'pilot-s{size}-{mode}-a{attempt}-p{p}',True)['ns'] for p in range(3)]
                if min(ns)>=5000000:break
                rounds=min(2000000,max(rounds+1,int(rounds*10000000/min(ns))))
            group=[]
            for block in range(12):
                for slot,policy in enumerate(ORDERS[block%6]):
                    row=execute(out,entry,args.n,rounds,policy,f'stock-s{size}-{mode}-n{args.n}-b{block}-s{slot}',True)
                    item={'size':size,'mode':mode,'n':args.n,'rounds':rounds,'block':block,'slot':slot,'policy':policy,**row};samples.append(item);group.append(item)
            med={p:statistics.median(r['ns'] for r in group if r['policy']==p)/rounds for p in range(3)}
            result={'size':size,'mode':mode,'n':args.n,'rounds':rounds,'ns_per_frame':med,'factory_inline_ratio':med[0]/med[1],'factory_fill_ratio':med[0]/med[2]};summary.append(result);print(result,flush=True)
    assert all(sha(p)==h for p,h in m['hashes'].items())
    (out/'samples.json').write_text(json.dumps(samples,indent=2));(out/'summary.json').write_text(json.dumps(summary,indent=2))


def self_test():
    for n in (0,1,17):
        for r in (1,3,7):
            for k in (0,2,506):
                expected=sum(f*19+7+sum(f*17+i*13 for i in range(n))+sum(f*13+17 for _ in range(k)) for f in range(r))
                assert expected==oracle(n,r,k)
    assert len(set(ORDERS))==6
    assert all(sum(order.index(p)==slot for order in ORDERS)==2 for p in range(3) for slot in range(3))
    assert all(source(s,False).count('function factory(')==1 for s in SIZES)
    print('Oracle, generator and order balance self-check passed.')


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('stage',choices=('self-test','build','measure'))
    parser.add_argument('--out',type=Path,default=HERE/'target/run1')
    parser.add_argument('--compiler',type=Path,default=HERE.parents[2]/'reports/owner-integration/candidate-selected.exe')
    parser.add_argument('--sizes',type=int,nargs='+',default=SIZES)
    parser.add_argument('--n',type=int,default=1)
    args=parser.parse_args();assert set(args.sizes)<=set(SIZES) and 0<=args.n<=4096
    if args.stage=='self-test':self_test()
    elif args.stage=='build':build(args)
    else:measure(args)
