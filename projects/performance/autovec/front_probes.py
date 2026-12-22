"""Frontend loan boundary and valid pointwise/read-read alias executions."""
import json
from pathlib import Path
import subprocess
from run import HERE,ROOT,command


def main():
    tn=ROOT/'reports/autovec/tn.exe';out=HERE/'target/frontend';out.mkdir(parents=True,exist_ok=True)
    common='import alloc.array;\nimport core.testing;\n'+(HERE/'kernels.tn').read_text().replace('function main():void {}','')
    good=common+'''
function main():void {
 let a=array.Array<f32>.with_capacity(8);let d=array.Array<f32>.with_capacity(8);
 let i:usize=0;while(i<8){a.push(1.0);d.push(0.0);i=i+1;}
 {let read input=a.slice();let write dst=d.slice_mut();axpy(input,input,write dst,8);}
 {let data=d.slice();i=0;while(i<8){testing.assert(data[i]==1.5);i=i+1;}}
 {let write data=d.slice_mut();inplace(write data,8);offset(write data,0,0,8);}
 {let data=d.slice();i=0;while(i<8){testing.assert(data[i]==1.75);i=i+1;}}
 println("read-read alias and pointwise: ok");
}
'''
    bad=common+'''
function main():void {
 let a=array.Array<f32>.with_capacity(8);let i:usize=0;
 while(i<8){a.push(1.0);i=i+1;}
 let read input=a.slice();let write dst=a.slice_mut();axpy(input,input,write dst,8);
}
'''
    good_file=out/'valid.tn';good_file.write_text(good,encoding='utf-8')
    bad_file=out/'conflict.tn';bad_file.write_text(bad,encoding='utf-8');records=[]
    for no_gc in [False,True]:
        for opt in ['-O0','-O2']:
            cmd=[tn,'run','--backend','llvm',opt,good_file]
            if no_gc:cmd+=['--no-gc']
            result=command(cmd,out/f'valid_{opt[1:]}_{no_gc}.log');assert result.strip()=='read-read alias and pointwise: ok'
            records.append({'valid':True,'no_gc':no_gc,'opt':opt,'output':result.strip()})
        cmd=[str(tn),'check',str(bad_file)]+(['--no-gc'] if no_gc else [])
        p=subprocess.run(cmd,capture_output=True,text=True,timeout=15)
        text=p.stdout+p.stderr;(out/f'conflict_{no_gc}.log').write_text(text,encoding='utf-8')
        assert p.returncode!=0 and ('E1101' in text or 'E1102' in text),text
        records.append({'valid':False,'no_gc':no_gc,'exit':p.returncode,'diagnostic':text})
    (out/'results.json').write_text(json.dumps(records,indent=2))
    print('PASS: four native GC/no-GC O0/O2 executions and two check-only conflicting-loan rejections')


if __name__=='__main__':main()
