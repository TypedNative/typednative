"""Isolate the outside-timer factory prelude with one relocation-only change."""
import json
from pathlib import Path
import re
import runpy
import statistics
import subprocess

from run import HERE, REPORT, ROOT, execute, load, sha


def main():
    out=REPORT/'setup-probe';out.mkdir()
    batch=HERE/'target/batch2';m=load(batch)
    base=runpy.run_path(str(HERE/'inspect.py'));flags=base['FLAGS']
    gc=REPORT/'assembly/batch-gc-layout'
    proof=json.loads((gc/'manifest.json').read_text(encoding='utf-8'))
    assert not proof['baseline_map_mismatches'] and sha(proof['exe'])==proof['exe_sha256']
    inputs={str(Path(__file__).resolve()):sha(__file__),str(gc/'manifest.json'):sha(gc/'manifest.json')}
    commands=[]
    def run(args,tag):
        p=subprocess.run([str(x) for x in args],cwd=ROOT,capture_output=True,text=True,timeout=180)
        (out/(tag+'.log')).write_text(p.stdout+p.stderr,encoding='utf-8')
        commands.append({'args':[str(x) for x in args],'exit':p.returncode});assert p.returncode==0,tag
    def assemble(source,name):
        obj=out/(name+'.obj')
        run(['clang','-cc1as','-triple','x86_64-pc-windows-msvc19.44.35230','-filetype','obj',
             '-target-cpu','x86-64','-tune-cpu','generic','-target-feature','+fast-15bytenop',
             '-mincremental-linker-compatible',source,'-o',obj],name+'-assemble')
        return obj
    def link(obj,info,name):
        exe=out/(name+'.exe')
        run(['clang',obj,info['runtime'],*flags,info['helper'],'-o',exe],name+'-link')
        return exe
    infos={'drop':m['bins']['drop-gc-stock'],'both':m['bins']['both-gc-stock']}
    changes=[]
    for name,info in list(infos.items())+ [('padded',{**infos['both'],'exe':proof['exe']})]:
        if name=='drop':
            src=out/'drop-emitted.s';run(['clang',info['ir'],*flags,'-S','-o',src],'drop-emit')
        else:src=gc/('both-gc-stock-pad48.s' if name=='padded' else 'both-gc-stock-roundtrip.s')
        inputs[str(src)]=sha(src)
        text=src.read_text(encoding='utf-8')
        text=re.sub(r'rex64 jmpq\s+\*%r(8|9|10|11|12|13|14|15)\b',
                    lambda match:'.byte 0x49, 0xff, 0x'+format(0xe0+int(match[1])-8,'02x'),text)
        original=out/(name+'-original.s');original.write_text(text,encoding='utf-8')
        obj=assemble(original,name+'-original');exe=link(obj,info,name+'-original')
        assert base['pe'](exe)==base['pe'](Path(info['exe'])),name+' roundtrip'
        pattern=r'callq\s+tn_f145\b'
        assert len(re.findall(pattern,text))==1,name+' independent prelude call'
        modified=out/(name+'-skip.s')
        modified.write_text(re.sub(pattern,'callq\tor_begin',text),encoding='utf-8')
        changed_obj=assemble(modified,name+'-skip');changed_exe=link(changed_obj,info,name+'-skip')
        a,ar=base['coff_text'](obj);b,br=base['coff_text'](changed_obj)
        assert a==b and len(ar)==len(br),name+' instruction bytes'
        diffs=[(x,y) for x,y in zip(ar,br) if x!=y]
        assert len(diffs)==1,diffs
        x,y=diffs[0];assert x[0]==y[0] and x[1]=='tn_f145' and y[1]=='or_begin' and x[2]==y[2],diffs
        sections_a,_=base['pe'](exe);sections_b,_=base['pe'](changed_exe)
        assert all({k:v for k,v in sections_a[s].items() if k!='sha256'}==
                   {k:v for k,v in sections_b[s].items() if k!='sha256'} for s in sections_a)
        label=name+'-skip';infos[label]={**info,'exe':str(changed_exe)}
        changes.append({'label':label,'instruction_bytes_equal':True,'relocations_changed':diffs,
                        'section_layout_equal':True,'sha256':sha(changed_exe)})
    for info in infos.values():inputs[info['exe']]=sha(info['exe'])
    # Both original layouts plus skip-prelude copies; the padded copy restores
    # reference code addresses and also omits the prelude.
    assert len(infos)==5
    (out/'proof.json').write_text(json.dumps({'changes':changes,'commands':commands,'inputs':inputs},indent=2),encoding='utf-8')
    groups=[(0,17),(0,4096),(1,4096),(2,4096)]
    old=json.loads((batch/'summary.json').read_text(encoding='utf-8'))
    rounds={(r['policy'],r['n']):r['rounds'] for r in old if r['mode']=='gc'}
    for name,info in infos.items():
        for policy,n in groups:execute(out,info,n,3,policy,f'verify-{name}-p{policy}-n{n}')
    execute(out,infos['padded-skip'],17,2,0,'negative-padded-skip',mutate=True)
    rows=[];summaries=[];names=list(infos)
    for policy,n in groups:
        group=[];r=rounds[policy,n]
        for block in range(10):
            order=[names[(i+block%5)%5] for i in (0,1,4,2,3)]
            if block>=5:order.reverse()
            for position,name in enumerate(order):
                row=execute(out,infos[name],n,r,policy,f'stock-p{policy}-n{n}-b{block}-s{position}',True)
                item={'policy':policy,'n':n,'rounds':r,'block':block,'position':position,'name':name,**row}
                rows.append(item);group.append(item)
        med={name:statistics.median(x['ns'] for x in group if x['name']==name) for name in infos}
        summaries.append({'policy':policy,'n':n,'rounds':r,'medians_ns':med,
                          'with_prelude':med['drop']/med['both'],
                          'without_prelude':med['drop-skip']/med['both-skip'],
                          'without_prelude_layout_restored':med['drop-skip']/med['padded-skip']})
    assert all(sha(p)==h for p,h in inputs.items())
    (out/'samples.json').write_text(json.dumps(rows,indent=2),encoding='utf-8')
    (out/'summary.json').write_text(json.dumps({'positive_verification':20,'negative_controls':1,
        'stock_samples':len(rows),'groups':summaries},indent=2),encoding='utf-8')
    print(json.dumps(summaries))


if __name__=='__main__':main()
