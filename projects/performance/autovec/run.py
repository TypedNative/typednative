"""Isolated scalar-loop legality experiments, preserving alias/trap semantics."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
import hashlib
import json
import math
import os
from pathlib import Path
import random
import re
import statistics
import struct
import subprocess

HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
KERNELS=['axpy','inplace','offset','checked','ordered']
SHAPES=['stock','hint','guards','both','versioned']
GUARD='''
define internal void @av_index_guard(i64 %i,i64 %n) alwaysinline {
entry:
 %ok = icmp ult i64 %i, %n
 br i1 %ok, label %done, label %bad
bad:
 call void @tn_bounds_check(i64 -1,i64 0)
 unreachable
done:
 ret void
}
'''


def command(args,log=None,timeout=150):
    p=subprocess.run(list(map(str,args)),cwd=ROOT,capture_output=True,text=True,encoding='utf-8',errors='replace',timeout=timeout)
    if log:Path(log).write_text(p.stdout+p.stderr,encoding='utf-8')
    if p.returncode:raise RuntimeError(f'exit {p.returncode}: {args}\n{p.stdout[-1000:]}\n{p.stderr[-3500:]}')
    return p.stdout


def f32(v):
    try:return struct.unpack('<f',struct.pack('<f',v))[0]
    except OverflowError:return math.copysign(math.inf,v)


def bits(v):return struct.unpack('<I',struct.pack('<f',v))[0]
def value(i):return f32(((i*5)%97)*.125)
def canon(u):return 0x7fc00000 if (u&0x7fffffff)>0x7f800000 else u


def digest(words,integer=False):
    h=1469598103934665603
    for u in words:
        h=((h^(u if integer else canon(u)))*1099511628211)&0xffffffffffffffff
    return h


@lru_cache(maxsize=2048)
def oracle(kind,n,rounds,scenario,pattern):
    length=2*n+32
    a=[value(i) for i in range(length)];b=[value(i+7) for i in range(length)]
    d=[-99.0 if kind in (1,4) else value(i) for i in range(length)]
    if pattern==1:
        raw=[0,0x80000000,1,0x80000001,0x7fffff,0x800000,0x7f7fffff,0xff7fffff,0x7f800000,0xff800000,0x7fc00001,0xffc00003]
        a=[struct.unpack('<f',struct.pack('<I',raw[i%12]))[0] for i in range(length)]
        b=[struct.unpack('<f',struct.pack('<I',raw[(i+3)%12]))[0] for i in range(length)];d=a.copy()
    if pattern==2:a=[f32([1e20,1.,-1e20,3.][i%4]) for i in range(length)]
    if kind==1 and scenario==1:b=a
    if kind==4:
        words=[0xdeadbeef]*length;limit=2 if scenario==4 else n
        for i in range(min(limit,n)):words[i]=i%251+1
        return digest(words,True),None
    if kind==5:
        acc=0.0
        for x in a[:n]:acc=f32(acc+x)
        return digest([bits(acc)]),bits(acc)
    if kind==1:
        limit={5:min(3,n) if n>3 else 0,6:min(2,n) if n>2 else 0,7:min(1,n) if n>1 else 0}.get(scenario,n)
        for i in range(limit):d[i]=f32(f32(a[i]*.5)+b[i])
    elif kind==3 and scenario>=8:
        src={9:4,10:11,12:0xffffffffffffffff,14:9,15:10}.get(scenario,0)
        dst={8:4,11:11,13:0xffffffffffffffff,14:9,15:10}.get(scenario,0)
        for _ in range(rounds):
            for i in range(n):
                if src+i>=10 or dst+i>=10:break
                d[dst+i]=f32(d[src+i]+.125)
    elif pattern==0:
        if kind==2 or scenario==0:
            for i in range(n):d[i]=f32(d[i]+rounds*.125)
        elif scenario==1:
            for i in range(n):d[i+1]=f32(d[0]+(i+1)*.125)
        elif scenario==2:
            for i in range(n):
                step=min(rounds,n-i);d[i]=f32(value(i+step)+step*.125)
        elif scenario==3:
            for i in range(n):d[n+1+i]=f32(value(i)+.125)
    else:
        src=1 if scenario==2 else 0;dst=1 if scenario==1 else n+1 if scenario==3 else 0
        for _ in range(rounds):
            for i in range(n):d[dst+i]=f32(d[src+i]+.125)
    return digest(map(bits,d)),None


def execute(exe,case):
    kind,n,rounds,scenario,pattern=case
    p=subprocess.run([str(exe),*map(str,case)],capture_output=True,text=True,encoding='utf-8',errors='replace',timeout=20)
    expected,result=oracle(*case)
    if scenario>=4 and scenario<=13 and n>0:
        m=re.fullmatch(r'trap=(-?\d+) hash=(\d+)\s*',p.stdout)
        assert p.returncode!=0 and m and int(m[2])==expected,(str(exe),case,p.returncode,p.stdout,p.stderr,expected)
        assert ('arithmetic overflow' if scenario==4 else 'index out of bounds') in p.stderr,(case,p.stderr)
        return {'exit':p.returncode,'hash':int(m[2]),'trap':int(m[1])}
    m=re.fullmatch(r'hash=(\d+) ns=(\d+) result=(\d+)\s*',p.stdout)
    assert p.returncode==0 and m and int(m[1])==expected,(str(exe),case,p.returncode,p.stdout,p.stderr,expected)
    if result is not None:assert canon(int(m[3]))==canon(result)
    return {'hash':int(m[1]),'ns':int(m[2]),'result':int(m[3])}


def summary(rows):
    a=sorted(v['ns']/1e6 for v in rows)
    return {'median_ms':statistics.median(a),'min_ms':a[0],'max_ms':a[-1],'p95_ms':a[min(len(a)-1,int(.95*len(a)))]}


def function(ir,symbol):
    return re.search(r'^define[^\n]*@'+re.escape(symbol)+r'\([^\n]*\{\n.*?^\}',ir,re.M|re.S)[0]


def hint_loops(ir,symbol):
    old=function(ir,symbol);new=old
    for loop_id in re.findall(r'!llvm.loop !(\d+)',old):
        node=re.search(r'^!'+loop_id+r' = distinct !\{[^\n]+\}',ir,re.M)[0]
        children=re.findall(r'!(\d+)',node.split('=',1)[1])[1:]
        flags=[p for p in children if re.search(r'^!'+p+r' = !\{!"llvm.loop.vectorize.enable", i1 (false|true)\}',ir,re.M)]
        assert len(flags)==1,(symbol,loop_id,node)
        # Nodes are module-unique; assert no other loop references this property.
        assert ir.count('!'+flags[0]+'}')==1
        ir=ir.replace('!'+flags[0]+' = !{!"llvm.loop.vectorize.enable", i1 false}', '!'+flags[0]+' = !{!"llvm.loop.vectorize.enable", i1 true}')
    assert new==old
    return ir


def adapters(symbols,versioned=False):
    out=[]
    for name,symbol in symbols.items():
        if name=='axpy':
            args='ptr %a, i64 %al, ptr %b, i64 %bl, ptr %d, i64 %dl, i64 %n'
            prep='%sa0 = insertvalue {ptr,i64} undef, ptr %a, 0\n %sa = insertvalue {ptr,i64} %sa0, i64 %al, 1\n %sb0 = insertvalue {ptr,i64} undef, ptr %b, 0\n %sb = insertvalue {ptr,i64} %sb0, i64 %bl, 1\n'
            actual='{ptr,i64} %sa, {ptr,i64} %sb, ptr %sd, i64 %n';valid=[('%al','%n'),('%bl','%n'),('%dl','%n')]
        elif name in ('inplace','offset'):
            args='ptr %d, i64 %dl, '+('i64 %s, i64 %t, ' if name=='offset' else '')+'i64 %n';prep=''
            actual='ptr %sd, '+('i64 %s, i64 %t, ' if name=='offset' else '')+'i64 %n';valid=[('%dl','%n')]
        elif name=='checked':
            args='ptr %a, i64 %al, ptr %d, i64 %dl, i64 %n';prep='%sa0 = insertvalue {ptr,i64} undef, ptr %a, 0\n %sa = insertvalue {ptr,i64} %sa0, i64 %al, 1\n';actual='{ptr,i64} %sa, ptr %sd, i64 %n';valid=[('%al','%n'),('%dl','%n')]
        else:
            args='ptr %a, i64 %al, i64 %n';prep='%sa0 = insertvalue {ptr,i64} undef, ptr %a, 0\n %sa = insertvalue {ptr,i64} %sa0, i64 %al, 1\n';actual='{ptr,i64} %sa, i64 %n';valid=[('%al','%n')]
        if name!='ordered':prep+='%sd0 = insertvalue {ptr,i64} undef, ptr %d, 0\n %sdv = insertvalue {ptr,i64} %sd0, i64 %dl, 1\n %sd = alloca {ptr,i64}, align 8\n store {ptr,i64} %sdv, ptr %sd, align 8\n'
        ret='float' if name=='ordered' else 'void'
        def call(target):
            result='%r_'+target
            return (result+' = ' if ret=='float' else '')+f'call {ret} @{target}({actual})\n '+('ret float '+result if ret=='float' else 'ret void')
        body=prep
        if versioned:
            terms=[]
            for i,(length,required) in enumerate(valid):
                body+=f'%sg{i} = icmp sge i64 {length}, 0\n %sz{i} = icmp ule i64 {required}, {length}\n %ok{i} = and i1 %sg{i}, %sz{i}\n';terms.append(f'%ok{i}')
            if name=='offset':
                for i,offset in enumerate(['%s','%t']):
                    body+=f'%off{i} = icmp ule i64 {offset}, %dl\n %left{i} = sub i64 %dl, {offset}\n %room{i} = icmp ule i64 %n, %left{i}\n %range{i} = and i1 %off{i}, %room{i}\n';terms.append(f'%range{i}')
            cond=terms[0]
            for i,term in enumerate(terms[1:]):body+=f'%and{i} = and i1 {cond}, {term}\n';cond=f'%and{i}'
            body+=f'br i1 {cond}, label %fast, label %slow\nfast:\n '+call(symbol+'_fast')+'\nslow:\n '+call(symbol)
        else:body+=call(symbol)
        out.append(f'define {ret} @av_{name}({args}) {{\nentry:\n {body}\n}}\n')
    return '\n'.join(out)


def fast_assumptions(name):
    text='';pairs=[]
    if name in ('axpy','checked','ordered'):
        text+='%av_al = extractvalue {ptr,i64} %a0, 1\n';pairs.append(('%av_al','%a3' if name=='axpy' else '%a2' if name=='checked' else '%a1'))
    if name=='axpy':text+='%av_bl = extractvalue {ptr,i64} %a1, 1\n';pairs.append(('%av_bl','%a3'))
    if name!='ordered':
        p='%a2' if name=='axpy' else '%a1' if name=='checked' else '%a0'
        n='%a3' if name in ('axpy','offset') else '%a2' if name=='checked' else '%a1'
        text+=f'%av_d = load {{ptr,i64}}, ptr {p}, align 8\n %av_dl = extractvalue {{ptr,i64}} %av_d, 1\n';pairs.append(('%av_dl',n))
    for i,(length,n) in enumerate(pairs):text+=f'%av_ok{i} = icmp ule i64 {n}, {length}\n call void @llvm.assume(i1 %av_ok{i})\n'
    if name=='offset':
        for i,p in enumerate(['%a1','%a2']):text+=f'%av_left{i} = sub i64 %av_dl, {p}\n %av_fit{i} = icmp ule i64 %a3, %av_left{i}\n call void @llvm.assume(i1 %av_fit{i})\n'
    return text


def variants(ir,symbols):
    # Keep the normal LLVM inliner. Forcing noinline here would prevent the
    # adapter's fresh descriptor alloca from disambiguating payload and metadata.
    ir=ir.replace('define dso_local i32 @main(','define dso_local i32 @av_tn_main(')
    # A34-15: the original strict reduction is already miscompiled by its forced
    # hint. Preserve the original source.ll/probe as RED evidence, and keep this
    # kernel scalar in every experimental variant; do not mask the baseline bug
    # by changing the mathematical oracle or using reassociation flags.
    reduction=function(ir,symbols['ordered'])
    for loop_id in re.findall(r'!llvm.loop !(\d+)',reduction):
        node=re.search(r'^!'+loop_id+r' = distinct !\{[^\n]+\}',ir,re.M)[0]
        child=re.findall(r'!(\d+)',node.split('=',1)[1])[1:]
        for flag in child:
            ir=ir.replace('!'+flag+' = !{!"llvm.loop.vectorize.enable", i1 true}','!'+flag+' = !{!"llvm.loop.vectorize.enable", i1 false}')
    output={}
    for shape in SHAPES:
        edited=ir
        if shape in ('hint','both'):
            for name,symbol in symbols.items():
                if name!='ordered':edited=hint_loops(edited,symbol)
        if shape in ('guards','both'):
            for symbol in symbols.values():
                body=function(edited,symbol);edited=edited.replace(body,body.replace('call void @tn_bounds_check(','call void @av_index_guard('))
            edited+=GUARD
        if shape=='versioned':
            for name,symbol in symbols.items():
                clone=function(edited,symbol).replace('@'+symbol+'(','@'+symbol+'_fast(',1).replace('define dso_local','define internal',1)
                clone='\n'.join(line for line in clone.splitlines() if '@llvm.dbg.' not in line)
                clone=re.sub(r',?\s*!dbg !\d+','',clone)
                clone=clone.replace('bb0:\n','bb0:\n '+fast_assumptions(name),1).replace('call void @tn_bounds_check(','call void @av_index_guard(')
                # Clone loops need their own IDs; shared loop properties retain
                # false for the original fallback.
                next_id=max(map(int,re.findall(r'^!(\d+) =',edited,re.M)))+10
                metadata=[]
                for i,old_id in enumerate(re.findall(r'!llvm.loop !(\d+)',clone)):
                    a=next_id+2*i;b=a+1;clone=clone.replace('!llvm.loop !'+old_id,'!llvm.loop !'+str(a))
                    enable='false' if name=='ordered' else 'true'
                    metadata+=[f'!{a} = distinct !{{!{a}, !{b}}}',f'!{b} = !{{!"llvm.loop.vectorize.enable", i1 {enable}}}']
                edited+='\n'+clone+'\n'+'\n'.join(metadata)+'\n'
            edited+='\ndeclare void @llvm.assume(i1)\n'+GUARD
        output[shape]=edited+'\n'+adapters(symbols,shape=='versioned')
    return output


def build(args,out):
    obj=out/'support.obj';command(['clang','-O2','-ffp-contract=off','-D_CRT_SECURE_NO_WARNINGS','-c',HERE.parent/'support.c','-o',obj])
    text=command([args.tn,'build','-O2','--no-gc','--emit-llvm','--emit-loops',HERE/'kernels.tn','-o',out/'source.exe'],out/'source-build.log')
    loops,ir=text.split("; ModuleID = 'typednative'",1);ir="; ModuleID = 'typednative'"+ir;(out/'source.ll').write_text(ir);(out/'source.loops').write_text(loops)
    symbols={name:re.search(r'!DISubprogram\(name: "'+name+r'", linkageName: "([^"]+)"',ir)[1] for name in KERNELS}
    libs=list((ROOT/'target/final-gates/debug/deps').glob('libcodegen_llvm*.rlib'));lib=max(libs,key=lambda p:p.stat().st_mtime)
    dumper=out/'dump.rs';dumper.write_text('fn main(){print!("{}",codegen_llvm::runtime_source_variant(true,false));}')
    dump=out/'dump.exe';command(['rustc','--edition=2021',dumper,'--extern',f'codegen_llvm={lib}','-L',f'dependency={lib.parent}','-o',dump])
    rt=command([dump]);assert rt.count('void tn_bounds_fail(void) {')==1
    rt='extern void av_trap_report(int);\n'+rt.replace('void tn_bounds_fail(void) {','void tn_bounds_fail(void) { av_trap_report(-1);',1).replace('void tn_arith_trap(int32_t kind) {','void tn_arith_trap(int32_t kind) { av_trap_report(kind);',1)
    runtime=out/'runtime.c';runtime.write_text(rt,encoding='utf-8')
    programs={}
    for profile in ['generic','native']:
        cpu=['-march=native'] if profile=='native' else []
        flags=['-O2','-ffp-contract=off','-fno-slp-vectorize',*cpu]
        runtime_obj=out/f'runtime_{profile}.obj';command(['clang',*flags,'-c',runtime,'-o',runtime_obj])
        driver_obj=out/f'driver_{profile}.obj';command(['clang',*flags,'-std=c11','-D_CRT_SECURE_NO_WARNINGS','-Wall','-Wextra','-Werror','-c',HERE/'driver.c','-o',driver_obj])
        programs[profile]={}
        for shape,modified in variants(ir,symbols).items():
            key=profile+'_'+shape;ll=out/f'{key}.ll';ll.write_text(modified,encoding='utf-8');exe=out/f'{key}.exe'
            remarks=['-Rpass=loop-vectorize','-Rpass-missed=loop-vectorize','-Rpass-analysis=loop-vectorize']
            command(['clang',*flags,*remarks,'-Wno-override-module',ll,driver_obj,runtime_obj,obj,'-o',exe],out/f'{key}-build.log')
            command(['clang',*flags,*remarks,'-Wno-override-module','-S',ll,'-o',out/f'{key}.s'],out/f'{key}-asm.log')
            command(['clang',*flags,'-Wno-override-module','-S','-emit-llvm',ll,'-o',out/f'{key}_optimized.ll'])
            programs[profile][shape]=str(exe);print('built',key,flush=True)
        reference=out/f'{profile}_c.exe';command(['clang',*flags,'-DAV_REFERENCE','-D_CRT_SECURE_NO_WARNINGS','-std=c11','-Wall','-Wextra','-Werror',HERE/'driver.c',runtime_obj,obj,'-o',reference],out/f'{profile}_c-build.log');programs[profile]['c']=str(reference)
    for tag,macro in [('eager','AV_EAGER'),('wrong','AV_WRONG_RECURRENCE')]:
        exe=out/f'{tag}.exe';command(['clang','-O2','-ffp-contract=off','-DAV_REFERENCE','-D'+macro,'-D_CRT_SECURE_NO_WARNINGS',HERE/'driver.c',out/'runtime_generic.obj',obj,'-o',exe]);programs[tag]=str(exe)
    (out/'symbols.json').write_text(json.dumps(symbols,indent=2))
    return programs


def source_hashes(args):return {str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in [Path(__file__),HERE/'driver.c',HERE/'kernels.tn',HERE.parent/'support.c',args.tn]}


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--tn',type=Path,default=ROOT/'reports/autovec/tn.exe');parser.add_argument('--out',type=Path,default=HERE/'target/final_reviewed');parser.add_argument('--verify-only',action='store_true');parser.add_argument('--skip-build',action='store_true');parser.add_argument('--repeat',type=int,default=21)
    args=parser.parse_args();args.tn=args.tn.resolve();out=args.out.resolve();out.mkdir(parents=True,exist_ok=True);manifest=out/'manifest.json'
    if args.skip_build:
        m=json.loads(manifest.read_text());assert m['sources']==source_hashes(args);programs=m['programs'];assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in m['hashes'].items())
    else:
        programs=build(args,out);paths=[*out.glob('*.exe'),*out.glob('*.ll'),*out.glob('*.s'),out/'runtime.c'];manifest.write_text(json.dumps({'sources':source_hashes(args),'programs':programs,'hashes':{str(p):hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}},indent=2))
    jobs=[]
    for profile in ['generic','native']:
        for shape,exe in programs[profile].items():
            for kind in range(1,6):
                for scenario in ([0,1,2,3] if kind==3 else [0,1] if kind==1 else [0]):
                    for pattern in ([0] if kind==4 else [0,1,2] if kind==5 else [0,1]):
                        for n in [0,1,3,4,7,8,9,17,257]:jobs.append((profile,shape,exe,(kind,n,3,scenario,pattern)))
            for kind,scenario in [(1,5),(1,6),(1,7),(4,4)]:jobs.append((profile,shape,exe,(kind,8,1,scenario,0)))
            for scenario in range(8,14):jobs.append((profile,shape,exe,(3,8,1,scenario,0)))
            for scenario,n in [(10,0),(11,0),(12,0),(13,0),(14,1),(15,0)]:jobs.append((profile,shape,exe,(3,n,1,scenario,0)))
            if shape in ['hint','versioned','c']:
                for n in [15,16,31,32,33,63,64,65,255,256,258]:
                    for kind,scenario in [(1,0),(2,0),(3,0),(3,1),(3,2),(3,3)]:jobs.append((profile,shape,exe,(kind,n,3,scenario,0)))
                for n in [16,32,64]:jobs.append((profile,shape,exe,(5,n,3,0,2)))
    def verify(job):
        profile,shape,exe,case=job
        return {'profile':profile,'shape':shape,'case':list(case),**execute(exe,case)}
    # Each process has private buffers/stdout and writes no shared fixture files.
    # The pool is closed before timing: headline samples stay strictly serial.
    with ThreadPoolExecutor(max_workers=8) as pool:checks=list(pool.map(verify,jobs))
    (out/'verification.json').write_text(json.dumps(checks,indent=2))
    eager=subprocess.run([programs['eager'],'1','8','1','5','0'],capture_output=True,text=True,timeout=10);match=re.search(r'hash=(\d+)',eager.stdout);assert eager.returncode!=0 and match and int(match[1])!=oracle(1,8,1,5,0)[0]
    wrong=subprocess.run([programs['wrong'],'3','17','1','1','0'],capture_output=True,text=True,timeout=10);assert wrong.returncode==92 and 'field mismatch' in wrong.stderr
    (out/'controls.json').write_text(json.dumps({'eager':{'exit':eager.returncode,'stdout':eager.stdout,'expected_original_hash':oracle(1,8,1,5,0)[0]},'wrong_packetized_recurrence':{'exit':wrong.returncode,'stderr':wrong.stderr}},indent=2))
    print('PASS:',len(checks),'field/FP/alias/trap checks and both negative controls',flush=True)
    if args.verify_only:return
    data={'method':{'repeat':args.repeat,'warmups':2,'note':'isolated TN IR clones, normal LLVM inlining; strict FP, SLP disabled; A34-15 ordered reduction quarantined scalar in every variant; runtime instrumentation only fires on traps, never timed; parallel validation pool closes before serial randomized fresh-process timings'},'cases':{}}
    rng=random.Random(20261126)
    patterns=[(1,0),(2,0),(3,0),(3,1),(3,3),(4,0)]
    for profile in ['generic','native']:
        for kind,scenario in patterns:
            for size,n,rounds in [('cache',256,1024),('stream',65536,32)]:
                # Prime the independent oracle before any timing sample.
                oracle(kind,n,rounds,scenario,0);rows={key:[] for key in programs[profile]}
                for i in range(args.repeat+2):
                    order=list(rows);rng.shuffle(order)
                    for shape in order:
                        v=execute(programs[profile][shape],(kind,n,rounds,scenario,0))
                        if i>=2:rows[shape].append(v)
                key=f'{profile}_{kind}_{scenario}_{size}';data['cases'][key]={'profile':profile,'kind':kind,'scenario':scenario,'n':n,'rounds':rounds,'size':size,'samples':rows,'summary':{k:summary(v) for k,v in rows.items()}}
                (out/'results.json').write_text(json.dumps(data,indent=2));print(key,{k:round(summary(v)['median_ms'],4) for k,v in rows.items()},flush=True)
    m=json.loads(manifest.read_text());assert m['sources']==source_hashes(args);assert all(hashlib.sha256(Path(p).read_bytes()).hexdigest()==h for p,h in m['hashes'].items())
    print('DONE:',sum(len(v) for row in data['cases'].values() for v in row['samples'].values()),'stock samples;',len(checks),'checks; hashes unchanged',flush=True)


if __name__=='__main__':main()
