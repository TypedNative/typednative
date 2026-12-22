"""Assert the specific IR/assembly evidence used by RESULTS.md."""
import json
import re
from run import HERE,command


def main():
    base=HERE/'target/final';bounds=HERE/'target/bounds'
    ir=(base/'native_O2_tn_no_gc.ll').read_text()
    match=re.search(r'!DISubprogram\(name: "factory", linkageName: "([^"]+)"',ir);assert match
    symbol=match[1]
    body=re.search(r'^define[^\n]*@'+re.escape(symbol)+r'\([^\n]*\{\n(.*?)^\}',ir,re.M|re.S)[1]
    assert 'call ptr @tn_alloc(i64 16, i64 16)' in body
    assert re.search(r'ret <4 x float>',body)
    asm=(base/'native_O2_tn_no_gc.s').read_text()
    factory=re.search(r'^'+symbol+r':.*?(?=^\.Lfunc_end)',asm,re.M|re.S)[0]
    assert re.search(r'callq\s+tn_alloc\b',factory) and re.search(r'callq\s+tn_dealloc\b',factory)
    counts={}
    for shape in ['stock','inline']:
        text=(bounds/f'tn_no_gc_{shape}.s').read_text()
        counts[shape]=len(re.findall(r'callq\s+tn_bounds_check_range\b',text))
    assert counts=={'stock':6,'inline':1},counts
    fp={}
    for language in ['c','rust','tn_no_gc']:
        text=(base/f'native_O2_{language}.s').read_text()
        fp[language]=len(re.findall(r'\bv(?:fmadd|fmsub|fnmadd|fnmsub)\w*',text))
    assert all(n==0 for n in fp.values()),fp
    loops=(base/'native_O2_tn_no_gc.loops').read_text()
    scalar_symbol=re.search(r'!DISubprogram\(name: "scalars", linkageName: "tn_f(\d+)"',ir)[1]
    scalar_loops=re.search(r'^function '+scalar_symbol+r':\n(.*?)(?=^function |\Z)',loops,re.M|re.S)[1]
    assert 'Skip' in scalar_loops and 'Vectorize' not in scalar_loops
    features=[line for line in command(['rustc','--print','cfg','-C','target-cpu=native']).splitlines() if line.startswith('target_feature=')]
    result={'factory_symbol':symbol,'factory_alloc_bytes':16,'factory_alloc_alignment':16,'bounds_calls_in_assembly':counts,
            'native_fma_instruction_counts':fp,'scalar_loop_verdicts':'Skip','native_rust_features':features,
            'note':'One remaining range-check call is the cold, guaranteed-failing diagnostic path. Assembly counts are static evidence, not executed-instruction counters.'}
    (HERE/'target/ir-evidence.json').write_text(json.dumps(result,indent=2))
    print('PASS: factory allocation/deallocation, 6->1 bounds calls, no FMA, scalar Skip, ISA features recorded')


if __name__=='__main__':main()
