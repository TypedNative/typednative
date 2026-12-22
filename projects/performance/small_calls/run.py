"""Frozen same-source stock cohorts. prepare never collects timing samples."""
from pathlib import Path
import argparse
import collections
import hashlib
import itertools
import json
import os
import re
import statistics
import struct
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
PINS = {a: ROOT / f'reports/call-specialization/tn-{name}.exe'
        for a, name in [('old', 'baseline'), ('new', 'candidate')]}
CASES = {'small_f32': (0, 'f32', 1), 'chain_f64': (1, 'f64', 16),
         'bits_u64': (2, 'u64', 8), 'repeated': (3, 'f32', 0), 'nohelper': (4, 'f32', 0)}


def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def run(command, log, env=None, expected=0):
    log = Path(log)
    require(not log.exists() and not Path(str(log) + '.exit').exists(), f'Would overwrite {log}')
    result = subprocess.run(list(map(str, command)), env=env, capture_output=True, timeout=180)
    log.write_bytes(result.stdout + result.stderr)
    Path(str(log) + '.exit').write_text(str(result.returncode), encoding='utf-8')
    require(result.returncode == expected, f'{log}: exit {result.returncode}, expected {expected}: {result.stderr[-1600:]!r}')
    return result.stdout.decode('utf-8').replace('\r', '')


def source(case):
    number, ty, _ = CASES[case]
    helpers, work = [], ''
    if case == 'small_f32':
        helpers = ['function h0(read x:f32):f32{return x*0.5+0.125;}']
        work = 'let value=h0(x);'
    elif case == 'chain_f64':
        helpers = [f'function h{i}(read x:f64):f64{{return x*0.5+{(i+1)*0.125};}}' for i in range(16)]
        work = 'let v0=h0(x);' + ''.join(f'let v{i}=h{i}(v{i-1});' for i in range(1, 16)) + 'let value=v15;'
    elif case == 'bits_u64':
        helpers = [f'function h{i}(read x:u64):u64{{return (x^{257+131*i})>>1;}}' for i in range(8)]
        work = 'let v0=h0(x);' + ''.join(f'let v{i}=h{i}(v{i-1});' for i in range(1, 8)) + 'let value=v7;'
    elif case == 'repeated':
        helpers = ['function shared(read x:f32):f32{return x*0.5+0.125;}']
        work = 'let first=shared(x);let second=shared(x+1.0);let value=first+second;'
    else:
        work = 'let value=x*0.5+0.125;'
    return '\n'.join(helpers) + f'''
extern(native) function b_prepare(which:usize):usize;
extern(native) function b_rounds():usize;extern(native) function b_visits():usize;
extern(native) function b_input():usize;extern(native) function b_output():usize;
extern(native) function b_now():u64;extern(native) function b_finish():usize;
extern(native) function b_barrier():void;
trusted function main():void{{let n=b_prepare({number});let rounds=b_rounds();let input=from_raw_parts(Ptr<{ty}>.from_address(b_input()),n+2);let output=from_raw_parts(Ptr<{ty}>.from_address(b_output()),n+2);
let start=b_now();let r:usize=0;while(r<rounds){{let i:usize=0;while(i<n){{let x=input[i];{work}output[i]=value;i=i+1;}}b_barrier();r=r+1;}}let elapsed=b_now()-start;
let fields=b_finish();print("ns=");print(elapsed);print(" fields=");print(fields);print(" rounds=");println(b_visits());}}
'''


def text_section(path):
    data = Path(path).read_bytes()
    require(data[:2] == b'MZ', 'Expected Windows PE')
    pe = struct.unpack_from('<I', data, 0x3c)[0]
    require(data[pe:pe+4] == b'PE\0\0', 'Invalid PE signature')
    count, opt = struct.unpack_from('<H', data, pe+6)[0], struct.unpack_from('<H', data, pe+20)[0]
    matches = []
    for i in range(count):
        at = pe + 24 + opt + 40*i
        if data[at:at+8].rstrip(b'\0') == b'.text':
            virtual = struct.unpack_from('<I', data, at+8)[0]
            size, offset = struct.unpack_from('<II', data, at+16)
            require(offset+size <= len(data), 'Truncated PE text')
            matches.append(dict(virtual_size=virtual, raw_size=size, sha256=hashlib.sha256(data[offset:offset+size]).hexdigest()))
    require(len(matches) == 1, 'Expected exactly one .text')
    return matches[0]


def helpers(ir):
    names = re.findall(r'!DISubprogram\(name: "((?:h\d+)|shared)", linkageName: "([^"]+)"', ir)
    found = {}
    for logical, physical in names:
        definition = next((l for l in ir.splitlines() if l.startswith('define ')
                           and (f'@{physical}(' in l or f'@"{physical}"(' in l)), None)
        require(definition is not None, f'No definition for helper {logical}')
        found[logical] = dict(symbol=physical, internal=definition.startswith('define internal '))
    return found


def cfg(ir):
    """Check work and both opaque bounds remain inside timed repeated control."""
    symbol = re.search(r'!DISubprogram\(name: "main", linkageName: "([^"]+)"', ir)
    require(symbol is not None, 'No TN main debug identity')
    match = re.search(r'^define[^\n]*@'+re.escape(symbol[1])+r'\([^\n]*\)[^\n]*\{\n(.*?)^}', ir, re.M|re.S)
    require(match is not None, 'No TN main definition')
    body = match[1]
    labels = list(re.finditer(r'^([A-Za-z0-9_.$-]+):', body, re.M))
    blocks = {}
    prefix = body[:labels[0].start()] if labels else body
    if prefix.strip(): blocks['$entry'] = prefix
    for i,l in enumerate(labels): blocks[l[1]] = body[l.end():labels[i+1].start() if i+1<len(labels) else len(body)]
    edges = {b:set(re.findall(r'label %([A-Za-z0-9_.$-]+)',t)) & blocks.keys() for b,t in blocks.items()}
    def reach(start, blocked=None):
        seen, todo = set(), [start]
        while todo:
            b=todo.pop()
            if b not in seen and b != blocked:
                seen.add(b);todo.extend(edges[b])
        return seen
    reachable=reach(next(iter(blocks)))
    barriers=[b for b in reachable if re.search(r'call void @b_barrier\(',blocks[b])]
    require(len(barriers)==1,'Need one round-barrier site')
    barrier=barriers[0];component=reach(barrier)&{b for b in reachable if barrier in reach(b)}
    require(len(component)>1,'Round loop eliminated')
    clocks=[b for b in reachable if re.search(r'call i64 @b_now\(',blocks[b])]
    before=[b for b in clocks if b not in component and barrier in reach(b) and b not in reach(barrier)]
    after=[b for b in clocks if b not in component and b in reach(barrier) and barrier not in reach(b)]
    require(len(before)==len(after)==1,'Loop not between clocks')
    deps=collections.defaultdict(set);var=r'%[A-Za-z0-9_.$-]+'
    for line in body.splitlines():
        d=re.match(r'\s*('+var+r') = (.*)',line)
        if d: deps[d[1]].update(re.findall(var,d[2]))
        s=re.search(r'\bstore [^,]+ ('+var+r'), ptr ('+var+r')',line)
        if s: deps[s[2]].add(s[1])
    def depends(v,seed):
        todo=[v];seen=set()
        while todo:
            x=todo.pop()
            if x==seed:return True
            if x not in seen:seen.add(x);todo.extend(deps[x])
        return False
    bounds={}
    for name in ('b_prepare','b_rounds'):
        seed=re.search(r'('+var+r') = (?:tail )?call i64 @'+name+r'\(',body)
        require(seed is not None,'Opaque bound missing')
        bounds[name]=[b for b in component if any(depends(c,seed[1]) for c in re.findall(r'br i1 ('+var+r'),',blocks[b]))]
        require(bounds[name],f'{name} no longer controls loop')
    stores=[b for b in component if re.search(r'\bstore (?:float |double |i64 |<)',blocks[b])]
    inner=[b for b in stores if any(b in reach(t,barrier) for t in edges[b] if t!=barrier)]
    require(inner,'No repeated output store inside n loop')
    return dict(main=symbol[1],round_barrier=barrier,clock_before=before[0],clock_after=after[0],
                bound_branches=bounds,work_blocks=inner)


def execute(out,key,b,n,rounds,tag,timed=False,mutate=False):
    env={**os.environ,'B_N':str(n),'B_ROUNDS':str(rounds),'B_TIMING':str(int(timed)),'B_MUTATE':str(int(mutate))}
    env.pop('TN_GC_THRESHOLD',None)
    if not timed:env['TN_GC_THRESHOLD']='1'
    text=run([b['exe']],out/(tag+'.log'),env,75 if mutate else 0)
    if mutate:
        require(text=='','Mutation unexpectedly printed success')
        require((out/(tag+'.log')).read_text().strip()=='field mismatch 1','Wrong mutation failure')
        return None
    m=re.fullmatch(r'ns=(\d+) fields=(\d+) rounds=(\d+)\s*',text)
    require(m is not None,f'Invalid output: {text!r}')
    ns,fields,visits=map(int,m.groups())
    require((ns>0)==timed and fields==2*(n+2) and visits==rounds,f'Oracle values mismatch: {key}')
    return dict(key=key,n=n,rounds=rounds,ns=ns,fields=fields,visits=visits)


def verify_frozen(m):
    for p,h in m['hashes'].items():require(sha(p)==h,f'Frozen input changed: {p}')
    for b in m['bins'].values():require(sha(b['exe'])==b['sha256'],f'Binary changed: {b["exe"]}')


def prepare(out):
    require(all(p.is_file() for p in PINS.values()),'Wait for both immutable compiler pins before preparing')
    out.mkdir(parents=True,exist_ok=False)
    obj=out/'support.o'
    run(['clang','--version'],out/'clang-version.log')
    run(['clang','-O2','-ffp-contract=off','-Wall','-Wextra','-Werror','-D_CRT_SECURE_NO_WARNINGS','-c',HERE/'support.c','-o',obj],out/'support-build.log')
    m=dict(hashes={str(p):sha(p) for p in (HERE/'run.py',HERE/'cli.py',HERE/'support.c',HERE/'README.md',obj,*PINS.values())},bins={},checks=[],negative=0)
    for case in CASES:
        src=out/(case+'.tn');src.write_text(source(case),encoding='utf-8');m['hashes'][str(src)]=sha(src)
        for opt,memory,arm in itertools.product(('O0','O2'),('gc','no_gc'),('old','new')):
            key=f'{case}-{opt}-{memory}-{arm}';exe=out/(key+'.exe')
            env={**os.environ,'TN_EXPERIMENTAL_OWNER_SLOTS':'0','TN_EXPERIMENTAL_DYNAMIC_LOOPS':'0','TN_EXPERIMENTAL_BOUNDS_CHECKS':'0','TN_INCR_DIR':str(out/'cache'),'TN_RUNTIME_CACHE_DIR':str(out/('runtime-'+memory))}
            command=[PINS[arm],'build','-'+opt,'--emit-llvm',src,'--link',obj,'-o',exe]+(['--no-gc'] if memory=='no_gc' else [])
            text=run(command,out/(key+'-build.log'),env)
            raw=text[text.index('; ModuleID'):];ll=out/(key+'.ll');ll.write_text(raw,encoding='utf-8')
            hh=helpers(raw);internal=sum(x['internal'] for x in hh.values())
            require(internal==(CASES[case][2] if opt=='O2' and arm=='new' else 0),f'Unexpected eligibility {key}: {hh}')
            b=dict(exe=str(exe),sha256=sha(exe),ir_sha256=sha(ll),case=case,opt=opt,memory=memory,arm=arm,
                compiler_sha256=sha(PINS[arm]),command=list(map(str,command)),helper_definitions=hh,internalized=internal,text=text_section(exe))
            if opt=='O2':
                optimized=out/(key+'-optimized.ll')
                flags=['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-S','-emit-llvm',ll,'-o',optimized]
                run(flags,out/(key+'-opt.log'))
                optimized_text=optimized.read_text(encoding='utf-8')
                b.update(optimized_sha256=sha(optimized),optimized_command=list(map(str,flags)),
                    surviving_helpers=[x['symbol'] for x in hh.values() if re.search(r'^define[^\n]*@'+re.escape(x['symbol'])+r'\(',optimized_text,re.M)],
                    cfg=cfg(optimized_text))
            m['bins'][key]=b
            for n in (0,1,17,257):m['checks'].append(execute(out,key,b,n,3,key+f'-check-{n}'))
            execute(out,key,b,17,3,key+'-mutation',mutate=True);m['negative']+=1
    controls=[]
    for case,memory in itertools.product(('repeated','nohelper'),('gc','no_gc')):
        prefix=f'{case}-O2-{memory}'
        a,b=(m['bins'][prefix+'-'+arm]['text'] for arm in ('old','new'))
        require(a==b,f'Unchanged control .text differs: {prefix}')
        controls.append(dict(case=case,memory=memory,identical=True,text=a))
    require(len(m['bins'])==40 and len(m['checks'])==160 and m['negative']==40,'Preparation matrix count mismatch')
    m['controls']=controls;verify_frozen(m)
    (out/'manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8')
    print('PASS preparation: 40 builds, 160 full-field positives, 40 balanced mutations; no timings',flush=True)


def measure(out):
    m=json.loads((out/'manifest.json').read_text());verify_frozen(m)
    dest=out/'timing';dest.mkdir(exist_ok=False);rows=[];summaries=[]
    for case,memory in itertools.product(CASES,('gc','no_gc')):
        for block in range(8):
            order=('old','new','new','old') if block%2==0 else ('new','old','old','new')
            for position,arm in enumerate(order):
                key=f'{case}-O2-{memory}-{arm}';tag=f'{case}-{memory}-b{block}-p{position}'
                row=execute(dest,key,m['bins'][key],4097,32,tag,True)
                row.update(case=case,memory=memory,arm=arm,block=block,position=position,log=str(dest/(tag+'.log')));rows.append(row)
        rr=[r for r in rows if r['case']==case and r['memory']==memory]
        med={a:statistics.median(r['ns'] for r in rr if r['arm']==a) for a in ('old','new')}
        ratios=[statistics.median(r['ns'] for r in rr if r['block']==b and r['arm']=='old')/statistics.median(r['ns'] for r in rr if r['block']==b and r['arm']=='new') for b in range(8)]
        summaries.append(dict(case=case,memory=memory,old_ns=med['old'],new_ns=med['new'],ratio=med['old']/med['new'],block_ratios=ratios,favorable_blocks=sum(r>1 for r in ratios)))
        print(summaries[-1],flush=True)
        for name,value in [('samples',rows),('summary',summaries)]: (dest/(name+'.json')).write_text(json.dumps(value,indent=2),encoding='utf-8')
    verify_frozen(m);require(len(rows)==320,'Expected 320 native observations');print('PASS 320 native observations',flush=True)


if __name__=='__main__':
    p=argparse.ArgumentParser();p.add_argument('action',choices=['prepare','measure']);p.add_argument('out',type=Path)
    args=p.parse_args();globals()[args.action](args.out.resolve())
