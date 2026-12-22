"""Inspect production code and build a separately labelled noinline diagnostic."""
import argparse
import importlib.util
import json
from pathlib import Path
import re

HERE = Path(__file__).resolve().parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result


bench = module('owner_copy_bench', HERE/'run.py')
previous = module('owner_copy_pe', HERE.parent/'owner_isolation/inspect.py')


def symbols(text):
    found = dict(re.findall(r'!DISubprogram\(name: "(factory|fill_payload|main)", linkageName: "([^"]+)"', text))
    assert set(found) == {'factory', 'fill_payload', 'main'}, found
    return found


def inspect(args):
    base = args.out.resolve();original = json.loads((base/'manifest.json').read_text())
    assert all(bench.sha(p)==h for p,h in original['hashes'].items())
    out = base/'inspection';out.mkdir(exist_ok=False)
    diagnostic = base/'noinline';diagnostic.mkdir(exist_ok=False)
    m = {'compiler': original['compiler'], 'bins': {}, 'hashes': dict(original['hashes']), 'checks': [],
         'interpretation': 'Diagnostic noinline factory and payload fill; not a production optimization.'}
    m['hashes'][str(Path(__file__).resolve())] = bench.sha(Path(__file__).resolve())
    m['hashes'][str(HERE.parent/'owner_isolation/inspect.py')] = bench.sha(HERE.parent/'owner_isolation/inspect.py')
    rows = []
    for key, entry in original['bins'].items():
        if entry['kind'] != 'stock':continue
        raw = Path(entry['ir']).read_text();names = symbols(raw)
        runtime, = (base/(entry['mode']+'-stock-rt')).glob('*.o')
        helper = base/'support.o'
        for p in (runtime, helper):m['hashes'][str(p)] = bench.sha(p)
        patched = raw
        for name in ('factory', 'fill_payload'):
            pattern = rf'^(define [^\n]*@{names[name]}\([^\n]*\)[^\n]*)( !dbg [^\n]*\{{)$'
            patched, count = re.subn(pattern, r'\1 noinline\2', patched, flags=re.M)
            assert count == 1, (key, name)
        diag_ir = diagnostic/(key+'.ll');diag_ir.write_bytes(patched.encode())
        diag_exe = diagnostic/(key+'.exe')
        bench.command(['clang', diag_ir, runtime, *bench.FLAGS, helper, '-o', diag_exe], diagnostic/(key+'-link.log'))
        diag_entry = {**entry, 'exe': str(diag_exe), 'ir': str(diag_ir), 'variant': 'noinline diagnostic'}
        m['bins'][key] = diag_entry
        for p in (diag_ir, diag_exe):m['hashes'][str(p)] = bench.sha(p)
        for policy in range(3):
            for n in (0,1,17):
                check = bench.execute(diagnostic, diag_entry, n, 3, policy, f'verify-{key}-p{policy}-n{n}')
                m['checks'].append({'key': key, 'policy': policy, 'n': n, **check})
            bench.execute(diagnostic, diag_entry, 17, 3, policy, f'negative-{key}-p{policy}', mutate=True)
        for variant, path in [('normal', Path(entry['ir'])), ('noinline', diag_ir)]:
            prefix = key+'-'+variant
            opt = out/(prefix+'.optimized.ll');asm = out/(prefix+'.s');obj = out/(prefix+'.o')
            bench.command(['clang', path, *bench.FLAGS, '-S', '-emit-llvm', '-o', opt], out/(prefix+'-opt.log'))
            bench.command(['clang', path, *bench.FLAGS, '-S', '-o', asm], out/(prefix+'-asm.log'))
            bench.command(['clang', path, *bench.FLAGS, '-c', '-o', obj], out/(prefix+'-object.log'))
            unwind = bench.command(['llvm-readobj', '--unwind', obj], out/(prefix+'-unwind.log'))
            frames = previous.unwind_records(unwind)
            funcs = previous.functions(opt.read_text())
            main = funcs[names['main']]
            detail = {}
            for name, symbol in names.items():
                body = funcs.get(symbol, '')
                (out/(prefix+'-'+name+'.ll')).write_bytes(body.encode())
                asm_text = asm.read_text()
                section = re.search(rf'^{symbol}:.*?^\.Lfunc_end\d+:', asm_text, re.M|re.S)
                if section:(out/(prefix+'-'+name+'.s')).write_bytes(section[0].encode())
                detail[name] = {'symbol': symbol, 'ir_header': body.splitlines()[0] if body else None,
                                'call_sites_in_main': len(re.findall(rf'\bcall\b[^\n]*@{symbol}(?:\.[^ (]+)?\(', main)),
                                'constant_memcpy_sizes_in_ir': re.findall(r'call void @llvm\.memcpy[^\n]*?i64 (\d+)', body),
                                'frame': frames.get(symbol),
                                'assembly_stack_subtracts': re.findall(r'subq\s+\$(\d+), %rsp', section[0]) if section else [],
                                'assembly_checked_stack_alloc': re.findall(r'movl\s+\$(\d+), %eax[^\n]*\n\s*callq\s+__chkstk', section[0]) if section else [],
                                'copy_assembly_lines': [s.strip() for s in section[0].splitlines() if re.search(r'\bmemcpy\b|\brep\b|\bmemmove\b', s)] if section else []}
            if variant == 'normal':
                relinked = out/(key+'-roundtrip.exe')
                bench.command(['clang', obj, runtime, *bench.FLAGS, helper, '-o', relinked], out/(key+'-roundtrip.log'))
                assert previous.pe(relinked)[0]['.text'] == previous.pe(Path(entry['exe']))[0]['.text'], key
            rows.append({'key': key, 'size': entry['size'], 'mode': entry['mode'], 'variant': variant, 'functions': detail})
        print('Inspected/roundtrip-verified', key, flush=True)
    assert all(bench.sha(p)==h for p,h in m['hashes'].items())
    (diagnostic/'manifest.json').write_text(json.dumps(m,indent=2))
    (out/'summary.json').write_text(json.dumps(rows,indent=2))
    (out/'hashes.json').write_text(json.dumps({str(p): bench.sha(p) for p in out.iterdir() if p.is_file()},indent=2))


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out',type=Path,default=HERE/'target/run1')
    inspect(parser.parse_args())
