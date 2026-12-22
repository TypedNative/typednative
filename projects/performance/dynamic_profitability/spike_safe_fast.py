"""IR-only spike: inline scalar wrapper, pure guard helper, separate vector kernel."""
from pathlib import Path
import hashlib,json,os,re,subprocess,statistics
from spike import command,sha,BASE,ROOT
from spike_packed import outline_predicate
OUT=ROOT/'projects/performance/dynamic_profitability/target/spike_safe_fast'

def replace_ssa(text,old,new):return re.sub(re.escape(old)+r'\b',new,text)
def fast_outline(ir,threshold):
 ir=outline_predicate(ir,threshold)
 guard=ir.index('dlv0_guard:');start=ir.rfind('define ',0,guard);end=ir.index('\n}',guard)
 f=ir[start:end];header=f[:f.index('\n')];prologue=f[f.index('bb0:\n'):f.index('dlv0_guard:')]
 prologue=prologue[:prologue.rfind('  br i1')]
 prologue=prologue.replace('%l0 = alloca ptr','%l0 = alloca { ptr, i64 }').replace('store ptr %a0,','store { ptr, i64 } %a0,')
 prologue='\n'.join(l.split(', !dbg')[0] for l in prologue.splitlines() if '@llvm.dbg.declare' not in l)
 # Snapshot identities in the original guard, before any mathematical helper.
 src=re.search(r'(%t\d+) = load \{ ptr, i64 \}, ptr %l1',f).group(1)
 dp=re.search(r'(%t\d+) = load ptr, ptr %l0',f).group(1)
 dst=re.search(r'(%t\d+) = load \{ ptr, i64 \}, ptr '+re.escape(dp)+r'\b',f).group(1)
 fast_start=f.index('\ndlv0_bb');fast=f[fast_start:]
 fast_header=re.search(r'\ndlv0_bb(\d+):',fast).group(1)
 original_header=f[f.index('\nbb1:'):];exit_id=re.search(r'br i1 [^,]+, label %bb\d+, label %bb(\d+)',original_header).group(1)
 fast=replace_ssa(fast,src,'%a1');fast=replace_ssa(fast,dst,'%a0');fast=replace_ssa(fast,'%t0','%a2')
 fast=re.sub(r'label %bb\d+','label %dlv_return',fast)
 fast='\n'.join(l.split(', !dbg')[0] for l in fast.splitlines())
 helper='\ndefine internal void @tn_dlv_fast_spike({ ptr, i64 } %a0, { ptr, i64 } %a1, i64 %a2) noinline nounwind nosync {\n'+prologue+f'\n  br label %dlv0_bb{fast_header}\n'+fast+'\ndlv_return:\n  ret void\n}\n'
 wrapper=f[:fast_start].replace(f'label %dlv0_bb{fast_header}','label %dlv0_run')
 wrapper+='\ndlv0_run:\n  call void @tn_dlv_fast_spike({ ptr, i64 } '+dst+', { ptr, i64 } '+src+', i64 %t0)\n  br label %bb'+exit_id+'\n'
 return ir[:start]+wrapper+ir[end:]+helper

def prepare():
 OUT.mkdir(parents=True,exist_ok=False);m={'hashes':{str(Path(__file__)):sha(__file__),str(Path(__file__).with_name('spike.py')):sha(Path(__file__).with_name('spike.py')),str(Path(__file__).with_name('spike_packed.py')):sha(Path(__file__).with_name('spike_packed.py'))},'bins':{}}
 for kind in ('f32','f64'):
  for mem in ('gc','no_gc'):
   runtime=list((BASE/('rt-'+mem)).glob('*.o'));assert len(runtime)==1
   on=(BASE/f'{kind}-{mem}-1.ll').read_text(encoding='utf-8');support=BASE/'support.o'
   for p in (runtime[0],support,BASE/f'{kind}-{mem}-1.ll'):m['hashes'][str(p)]=sha(p)
   for threshold in (32,64,128,256):
    key=f'{kind}-{mem}-fast{threshold}';ll=OUT/(key+'.ll');ll.write_bytes(fast_outline(on,threshold).replace(' inlinehint ', ' alwaysinline ').encode());exe=OUT/(key+'.exe');opt=OUT/(key+'-optimized.ll')
    command(['clang','-O2','-ffp-contract=off','-fno-slp-vectorize','-Rpass=inline','-Rpass-missed=inline','-S','-emit-llvm',ll,'-o',opt],OUT/(key+'-opt.log'))
    ir=opt.read_text(encoding='utf-8');assert 'fmul <' in ir and 'fadd <' in ir
    command(['clang','-O2','-ffp-contract=off',ll,runtime[0],support,'-o',exe],OUT/(key+'-link.log'))
    m['bins'][key]={'exe':str(exe),'sha256':sha(exe),'ll':sha(ll),'optimized':sha(opt)}
    for n,overlap in ((0,0),(1,0),(17,0),(33,0),(65,0),(4097,0),(262145,0),(17,1)):
     env={**os.environ,'DB_N':str(n),'DB_ROUNDS':'3','DB_OVERLAP':str(overlap),'DB_TIMING':'0','DB_MUTATE':'0'}
     text=command([exe],OUT/f'{key}-check-{n}-{overlap}.log',env);assert text==f'ns=0 fields={2*(n+2)}\n',text
    command([exe],OUT/f'{key}-mutation.log',{**env,'DB_N':'17','DB_OVERLAP':'0','DB_MUTATE':'1'},75)
 OUT.joinpath('manifest.json').write_text(json.dumps(m,indent=2),encoding='utf-8');print('prepared',len(m['bins']),'guard-preserving inline-wrapper prototypes',flush=True)
if __name__=='__main__':prepare()
