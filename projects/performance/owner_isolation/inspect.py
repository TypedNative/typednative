"""Inspect the original owner-return snapshots; never run a benchmark executable.

Usage: python projects/performance/owner_isolation/inspect.py --out reports/owner-isolation/assembly/run1
The output directory must not exist. Only Python's stdlib and C:/llvm/bin are used.
"""
import argparse
import difflib
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[3]
SNAPSHOTS = ROOT / 'projects/performance/owner_returns/target'
LLVM = Path('C:/llvm/bin')
FLAGS = ['-Wno-override-module', '-O2', '-ffp-contract=off', '-fno-slp-vectorize']
WANTED = ('factory', 'fill', 'independent', 'main')


def sha(data):
    return hashlib.sha256(data).hexdigest()


def pe(path):
    """Read section bytes, RVAs, and the single COFF timestamp of a PE32+ image."""
    data = path.read_bytes()
    assert data[:2] == b'MZ', path
    off = struct.unpack_from('<I', data, 0x3c)[0]
    assert data[off:off+4] == b'PE\0\0', path
    count, = struct.unpack_from('<H', data, off+6)
    optional, = struct.unpack_from('<H', data, off+20)
    assert struct.unpack_from('<H', data, off+24)[0] == 0x20b
    sections = {}
    for i in range(count):
        pos = off+24+optional+40*i
        name = data[pos:pos+8].rstrip(b'\0').decode('ascii')
        virtual, rva, raw_size, raw_off = struct.unpack_from('<IIII', data, pos+8)
        assert raw_off+raw_size <= len(data)
        sections[name] = dict(rva=rva, virtual_size=virtual, raw_size=raw_size,
                              raw_offset=raw_off, sha256=sha(data[raw_off:raw_off+raw_size]))
    normalized = bytearray(data)
    normalized[off+8:off+12] = b'\0'*4
    return sections, sha(normalized)


def functions(text):
    return {m[1]: m[0] for m in re.findall(
        r'(^define [^\n]*@([^ (]+)\([^\n]*\)[^\n]*\{\n.*?^\})', text, re.M | re.S)}


def unwind_records(text):
    records = {}
    for block in text.split('  RuntimeFunction {')[1:]:
        start = re.search(r'StartAddress: (\S+) \(', block)
        end = re.search(r'EndAddress: \S+ \+0x([0-9A-Fa-f]+)', block)
        assert start and end, block
        alloc = sum(map(int, re.findall(r'ALLOC_\w+ size=(\d+)', block)))
        pushes = len(re.findall(r'PUSH_NONVOL reg=', block))
        records[start[1]] = dict(code_bytes=int(end[1], 16), stack_alloc=alloc,
                                pushed_bytes=8*pushes, frame_bytes=alloc+8*pushes)
    return records


def canonical_ir(body):
    lines = []
    for line in body.splitlines():
        if '#dbg_' in line:
            continue
        lines.append(re.sub(r',? !(?:dbg|DIAssignID) !\d+', '', line))
    return '\n'.join(lines)+'\n'


def inspect_matrix(manifest_path, out):
    """Inspect only the eight stock bins of the parent's four-variant matrix."""
    manifest_path = manifest_path.resolve()
    manifest = json.loads(manifest_path.read_text())
    commands, inputs, rows = [], {}, {}
    for path in (manifest_path, Path(__file__).resolve()):
        inputs[str(path)] = sha(path.read_bytes())
    for key, entry in manifest['bins'].items():
        if entry['kind'] != 'stock':
            continue
        for field in ('exe', 'ir', 'runtime', 'helper'):
            path = Path(entry[field])
            digest = sha(path.read_bytes())
            assert digest == manifest['hashes'][str(path)], path
            inputs[str(path)] = digest
        original = Path(entry['ir'])
        prefix = out/key

        def run(tool, argv, suffix):
            cmd = [str(LLVM/(tool+'.exe')), *map(str, argv)]
            result = subprocess.run(cmd, cwd=ROOT, capture_output=True, timeout=180)
            log = key+suffix
            (out/log).write_bytes(result.stdout+result.stderr)
            commands.append(dict(argv=cmd, cwd=str(ROOT), exit=result.returncode, log=log))
            (out/'commands.json').write_text(json.dumps(commands, indent=2)+'\n')
            assert result.returncode == 0, log
            return result.stdout.decode('utf-8', errors='replace')

        opt_ir, obj = prefix.with_suffix('.optimized.ll'), prefix.with_suffix('.obj')
        run('clang', [original, *FLAGS, '-S', '-emit-llvm', '-o', opt_ir], '-opt.log')
        run('clang', [original, *FLAGS, '-c', '-o', obj], '-object.log')
        asm = run('llvm-objdump', ['-dr', '--x86-asm-syntax=intel', obj], '-object.asm')
        cv = run('llvm-readobj', ['--codeview', obj], '-codeview.txt')
        mapping = dict(re.findall(r'!DISubprogram\(name: "(factory|main|fill|audit)", linkageName: "([^"]+)"', original.read_text()))
        assert set(mapping) == {'factory', 'main', 'fill', 'audit'}
        optimized = functions(opt_ir.read_text())
        info = {}
        for name, symbol in mapping.items():
            proc = next(b for b in cv.split('GlobalProcIdSym {')[1:]
                        if re.search(r'LinkageName: '+re.escape(symbol)+r'\n', b))
            length = int(re.search(r'CodeSize: 0x([0-9A-Fa-f]+)', proc)[1], 16)
            match = re.search(r'^[0-9a-f]+ <'+re.escape(symbol)+r'>:\n.*?(?=^[0-9a-f]+ <|\Z)', asm, re.M | re.S)
            assert match, symbol
            start = int(re.search(r'^([0-9a-f]+)', match[0])[1], 16)
            instructions = re.findall(r'^\s*([0-9a-f]+): ([0-9a-f]{2}(?: [0-9a-f]{2})*)[ \t]+(.*)', match[0], re.M)
            code = b''.join(bytes.fromhex(h) for a, h, _ in instructions if int(a, 16) < start+length)
            assert len(code) == length
            relocs = [(int(a, 16)-start, target) for a, target in re.findall(
                r'^\s*([0-9a-f]+):\s+IMAGE_REL_AMD64_REL32\s+(\S+)', match[0], re.M)]
            info[name] = dict(symbol=symbol, code_bytes=length, code_sha256=sha(code), relocations=relocs,
                              stack_alloc=int(re.search(r'TotalFrameBytes: 0x([0-9A-Fa-f]+)', proc)[1], 16),
                              pushed_bytes=int(re.search(r'BytesOfCalleeSavedRegisters: 0x([0-9A-Fa-f]+)', proc)[1], 16))
            (out/(key+'-'+name+'.asm')).write_text(match[0])
            (out/(key+'-'+name+'.optimized.ll')).write_text(optimized[symbol]+'\n')
        sections, normalized = pe(Path(entry['exe']))
        rows[key] = dict(functions=info, saved_sections=sections, saved_normalized_image_sha256=normalized)
    print('CPU_COMPILE_WORK_FINISHED: eight stock objects and optimized modules produced.', flush=True)
    pairs = {}
    for mode in ('gc', 'no_gc'):
        for a, b in (('none', 'drop'), ('owner', 'both')):
            left, right = rows[a+'-'+mode+'-stock'], rows[b+'-'+mode+'-stock']
            pairs[a+'-'+b+'-'+mode] = dict(
                saved_text_and_layout_equal=left['saved_sections']['.text'] == right['saved_sections']['.text'],
                saved_normalized_image_equal=left['saved_normalized_image_sha256'] == right['saved_normalized_image_sha256'],
                functions_equal=left['functions'] == right['functions'])
    for path, digest in inputs.items():
        assert sha(Path(path).read_bytes()) == digest, path
    for name, value in (('summary.json', rows), ('pairs.json', pairs), ('inputs.json', inputs)):
        (out/name).write_text(json.dumps(value, indent=2)+'\n')
    outputs = {p.name: sha(p.read_bytes()) for p in sorted(out.iterdir()) if p.is_file()}
    (out/'outputs.json').write_text(json.dumps(outputs, indent=2)+'\n')
    print(json.dumps(pairs, indent=2), flush=True)


def coff_text(path):
    data = path.read_bytes()
    machine, count, _, symbols, symbol_count, optional, _ = struct.unpack_from('<HHIIIHH', data)
    assert machine == 0x8664 and optional == 0
    strings = symbols+18*symbol_count

    def symbol_name(index):
        name = data[symbols+18*index:symbols+18*index+8]
        if name[:4] == bytes(4):
            pos = strings+struct.unpack_from('<I', name, 4)[0]
            return data[pos:data.index(b'\0', pos)].decode()
        return name.rstrip(b'\0').decode()

    for i in range(count):
        pos = 20+40*i
        if data[pos:pos+8].rstrip(b'\0') != b'.text':
            continue
        size, start, reloc_start = struct.unpack_from('<III', data, pos+16)
        reloc_count = struct.unpack_from('<H', data, pos+32)[0]
        relocs = []
        for j in range(reloc_count):
            address, index, kind = struct.unpack_from('<IIH', data, reloc_start+10*j)
            relocs.append((address, symbol_name(index), kind))
        return data[start:start+size], relocs
    raise AssertionError('No .text: '+str(path))


def layout48(out):
    """Diagnostic only: restore the original candidate's post-factory addresses."""
    src = SNAPSHOTS/'candidate_v2'
    original = src/'no_gc_stock.ll'
    saved = src/'no_gc_stock.exe'
    runtime, = (src/'no_gc_stock_runtime').glob('*.o')
    helper = src/'support.o'
    inputs = {str(p): sha(p.read_bytes()) for p in (original, saved, runtime, helper, Path(__file__).resolve())}
    source_manifest = json.loads((src/'manifest.json').read_text())
    for p in (original, saved, runtime, helper):
        assert inputs[str(p)] == source_manifest['hashes'][str(p)]
    commands = []

    def run(tool, argv, log):
        cmd = [str(LLVM/(tool+'.exe')), *map(str, argv)]
        result = subprocess.run(cmd, cwd=ROOT, capture_output=True, timeout=180)
        (out/log).write_bytes(result.stdout+result.stderr)
        commands.append(dict(argv=cmd, exit=result.returncode, cwd=str(ROOT), log=log))
        (out/'commands.json').write_text(json.dumps(commands, indent=2)+'\n')
        assert result.returncode == 0, log
        return result.stdout.decode('utf-8', errors='replace')

    assembly = out/'candidate-no_gc-original.s'
    run('clang', [original, *FLAGS, '-S', '-o', assembly], 'emit-assembly.log')
    text = assembly.read_text()
    # LLVM's text printer emits rex64 plus an extended-register REX on reassembly.
    # Preserve the direct object's three-byte encoding in both diagnostic inputs.
    for register, modrm in (('r10', 'e2'), ('r9', 'e1')):
        pattern = r'rex64 jmpq\s+\*%'+register+r'\b'
        assert len(re.findall(pattern, text)) == 1
        text = re.sub(pattern, '.byte 0x49, 0xff, 0x'+modrm, text)
    roundtrip_assembly = out/'candidate-no_gc-roundtrip.s'
    roundtrip_assembly.write_text(text)
    marker = '\t.p2align\t4\ntn_f143:'
    assert text.count(marker) == 1
    modified = text.replace(marker, '\t.space 48, 0x90\n'+marker, 1)
    padded_assembly = out/'candidate-no_gc-pad48.s'
    padded_assembly.write_text(modified)
    objects = {}
    images = {}
    maps = {}
    for tag, asm in (('roundtrip', roundtrip_assembly), ('pad48', padded_assembly)):
        obj = out/('candidate-no_gc-'+tag+'.obj')
        exe = out/('candidate-no_gc-'+tag+'.exe')
        mapfile = exe.with_suffix('.map')
        # Match the direct backend's 15-byte NOP policy, not cc1as's default.
        run('clang', ['-cc1as', '-triple', 'x86_64-pc-windows-msvc19.44.35230',
                      '-filetype', 'obj', '-target-cpu', 'x86-64', '-tune-cpu', 'generic',
                      '-target-feature', '+fast-15bytenop', '-mincremental-linker-compatible',
                      asm, '-o', obj], tag+'-assemble.log')
        run('llvm-objdump', ['-dr', '--x86-asm-syntax=intel', obj], tag+'-object.asm')
        run('clang', [obj, runtime, *FLAGS, helper, '-o', exe, '-Wl,/map:'+str(mapfile)], tag+'-link.log')
        objects[tag] = coff_text(obj)
        images[tag] = pe(exe)
        maps[tag] = dict((name, int(va, 16)) for name, va in re.findall(
            r'^\s+[0-9a-fA-F]{4}:[0-9a-fA-F]{8}\s+(\S+)\s+([0-9a-fA-F]{16})\b', mapfile.read_text(), re.M))
    saved_sections, saved_normalized = pe(saved)
    assert images['roundtrip'][0]['.text'] == saved_sections['.text']
    assert images['roundtrip'][1] == saved_normalized
    raw, relocs = objects['roundtrip']
    padded, padded_relocs = objects['pad48']
    # The marker is before alignment; the emitted factory ends eight bytes before fill.
    insertion = maps['roundtrip']['tn_f143']-0x140001000-8
    assert raw[insertion:insertion+8] == bytes.fromhex('0f 1f 84 00 00 00 00 00')
    assert padded[insertion:insertion+48] == b'\x90'*48
    assert padded[:insertion]+padded[insertion+48:] == raw
    adjusted = [(a-48 if a >= insertion+48 else a, symbol, kind) for a, symbol, kind in padded_relocs]
    assert adjusted == relocs, 'Machine relocation changed beyond the insertion shift'
    historical = ROOT/'reports/owner-isolation/assembly/original-final/baseline_no_gc.map'
    inputs[str(historical)] = sha(historical.read_bytes())
    baseline = dict((name, int(va, 16)) for name, va in re.findall(
        r'^\s+[0-9a-fA-F]{4}:[0-9a-fA-F]{8}\s+(\S+)\s+([0-9a-fA-F]{16})\b', historical.read_text(), re.M))
    restored = {name: maps['pad48'][name] for name in ('tn_f143', 'tn_f145', 'tn_f146', 'or_now')}
    assert all(address == baseline[name] for name, address in restored.items())
    map_mismatches = {name: [baseline[name], address] for name, address in maps['pad48'].items()
                      if name in baseline and address != baseline[name]}
    for path, digest in inputs.items():
        assert sha(Path(path).read_bytes()) == digest
    result = dict(exe=str(out/'candidate-no_gc-pad48.exe'), diagnostic_only=True, benchmark_executions=0,
                  inputs=inputs, insertion_object_offset=insertion, padding_bytes=48,
                  roundtrip_saved_text_equal=True, roundtrip_normalized_image_equal=True,
                  object_text_equal_after_removing_padding=True, object_relocations_equal_after_address_adjustment=True,
                  restored_vas=restored, baseline_map_mismatches=map_mismatches,
                  padded_sections=images['pad48'][0])
    (out/'manifest.json').write_text(json.dumps(result, indent=2)+'\n')
    outputs = {p.name: sha(p.read_bytes()) for p in sorted(out.iterdir()) if p.is_file()}
    (out/'outputs.json').write_text(json.dumps(outputs, indent=2)+'\n')
    print('CPU_COMPILE_WORK_FINISHED: roundtrip and diagnostic pad48 linked and proved.', flush=True)
    print(json.dumps(result, indent=2), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--manifest', type=Path, help='Parent matrix manifest; inspect its stock bins only')
    parser.add_argument('--layout48', action='store_true', help='Build the original candidate diagnostic padding replay')
    args = parser.parse_args()
    out = args.out.resolve()
    allowed = (ROOT / 'reports/owner-isolation/assembly').resolve()
    assert out.is_relative_to(allowed) and out != allowed, out
    out.mkdir(parents=True, exist_ok=False)
    if args.layout48:
        assert not args.manifest
        layout48(out)
        return
    if args.manifest:
        inspect_matrix(args.manifest, out)
        return
    commands = []
    inputs = {}

    def run(tool, argv, log):
        cmd = [str(LLVM / (tool+'.exe')), *map(str, argv)]
        result = subprocess.run(cmd, cwd=ROOT, capture_output=True, timeout=180)
        (out / log).write_bytes(result.stdout+result.stderr)
        commands.append(dict(argv=cmd, cwd=str(ROOT), exit=result.returncode, log=log))
        (out / 'commands.json').write_text(json.dumps(commands, indent=2)+'\n')
        assert result.returncode == 0, (cmd, result.stderr.decode(errors='replace'))
        return result.stdout.decode('utf-8', errors='replace')

    def pin(path):
        inputs[str(path.relative_to(ROOT))] = sha(path.read_bytes())

    version = run('clang', ['--version'], 'clang-version.log')
    pin(Path(__file__).resolve())
    pin(ROOT/'crates/link/src/lib.rs')
    rows = {}
    for label in ('baseline', 'candidate'):
        src = SNAPSHOTS / (label+'_v2')
        manifest = json.loads((src/'manifest.json').read_text())
        pin(src/'manifest.json')
        assert version == (src/'clang-version.log').read_text(), 'Compiler version changed'
        for mode in ('gc', 'no_gc'):
            tag = mode+'_stock'
            key = label+'_'+mode
            prefix = out/key
            original = src/(tag+'.ll')
            exe = src/(tag+'.exe')
            support = src/'support.o'
            runtimes = list((src/(tag+'_runtime')).glob('*.o'))
            assert len(runtimes) == 1, runtimes
            runtime = runtimes[0]
            for path in (original, exe, support, runtime, src/(tag+'.tn')):
                pin(path)
                assert sha(path.read_bytes()) == manifest['hashes'][str(path)], path
            raw = original.read_text()
            mapping = dict(re.findall(
                r'!DISubprogram\(name: "(factory|fill|independent|main)", linkageName: "([^"]+)"', raw))
            assert set(mapping) == set(WANTED), mapping
            opt_ir = prefix.with_suffix('.optimized.ll')
            obj = prefix.with_suffix('.obj')
            run('clang', [original, *FLAGS, '-S', '-emit-llvm', '-o', opt_ir], key+'-opt.log')
            run('clang', [original, *FLAGS, '-c', '-o', obj], key+'-object.log')
            asm = run('llvm-objdump', ['-dr', '--x86-asm-syntax=intel', obj], key+'-object.asm')
            uw = run('llvm-readobj', ['--unwind', '--sections', '--symbols', obj], key+'-object.txt')
            cv = run('llvm-readobj', ['--codeview', obj], key+'-codeview.txt')
            records = unwind_records(uw)
            optimized = functions(opt_ir.read_text())
            raw_functions = functions(raw)
            info = {}
            for name, symbol in mapping.items():
                body = optimized.get(symbol, '')
                callers = [sym for sym, b in optimized.items()
                           if re.search(r'\b(?:call|invoke)\b[^\n]*@'+re.escape(symbol)+r'\(', b)]
                info[name] = dict(symbol=symbol, retained=bool(body), callers=callers,
                                  unwind=records.get(symbol),
                                  calls=re.findall(r'\b(?:call|invoke)\b[^\n]*@([^ (]+)\(', body))
                (out/(key+'-'+name+'.optimized.ll')).write_text(body+'\n')
                (out/(key+'-'+name+'.original.ll')).write_text(raw_functions[symbol]+'\n')
                (out/(key+'-'+name+'.canonical.ll')).write_text(canonical_ir(body))
                match = re.search(r'^[0-9a-f]+ <'+re.escape(symbol)+r'>:\n.*?(?=^[0-9a-f]+ <|\Z)', asm, re.M | re.S)
                assert match, symbol
                (out/(key+'-'+name+'.asm')).write_text(match[0])
                proc = next(b for b in cv.split('GlobalProcIdSym {')[1:]
                            if re.search(r'LinkageName: '+re.escape(symbol)+r'\n', b))
                length = int(re.search(r'CodeSize: 0x([0-9A-Fa-f]+)', proc)[1], 16)
                frame = int(re.search(r'TotalFrameBytes: 0x([0-9A-Fa-f]+)', proc)[1], 16)
                saved = int(re.search(r'BytesOfCalleeSavedRegisters: 0x([0-9A-Fa-f]+)', proc)[1], 16)
                start = int(re.search(r'^([0-9a-f]+)', match[0])[1], 16)
                instructions = re.findall(r'^\s*([0-9a-f]+): ([0-9a-f]{2}(?: [0-9a-f]{2})*)[ \t]+(.*)', match[0], re.M)
                code = b''.join(bytes.fromhex(h) for a, h, _ in instructions if int(a, 16) < start+length)
                assert len(code) == length, (symbol, length, len(code))
                relocs = [(int(a, 16)-start, target) for a, target in re.findall(
                    r'^\s*([0-9a-f]+):\s+IMAGE_REL_AMD64_REL32\s+(\S+)', match[0], re.M)]
                info[name].update(code_bytes=length, codeview_frame_alloc=frame,
                                  pushed_bytes=saved, total_stack_delta=frame+saved,
                                  object_offset=start, object_code_sha256=sha(code),
                                  relocations=relocs)
            # Same input order as build_llvm_kind; a map provides executable RVAs.
            relinked = prefix.with_suffix('.exe')
            mapfile = prefix.with_suffix('.map')
            run('clang', [obj, runtime, *FLAGS, support, '-o', relinked,
                          '-Wl,/map:'+str(mapfile)], key+'-relink.log')
            old_sections, old_norm = pe(exe)
            new_sections, new_norm = pe(relinked)
            exact_text = old_sections['.text'] == new_sections['.text']
            maptext = mapfile.read_text()
            for entry in info.values():
                address = re.search(r'\b'+re.escape(entry['symbol'])+r'\s+([0-9A-Fa-f]{16})\b', maptext)
                assert address
                entry['executable_va'] = int(address[1], 16)
                entry['executable_rva'] = entry['executable_va']-0x140000000
                section = old_sections['.text']
                offset = section['raw_offset']+entry['executable_rva']-section['rva']
                entry['saved_executable_code_sha256'] = sha(exe.read_bytes()[offset:offset+entry['code_bytes']])
            run('llvm-objdump', ['-d', '--x86-asm-syntax=intel', exe], key+'-saved-exe.asm')
            rows[key] = dict(compiler_sha256=manifest['compiler_sha256'], functions=info,
                             original_sections=old_sections, relinked_sections=new_sections,
                             text_bytes_and_layout_equal=exact_text,
                             coff_timestamp_normalized_image_equal=old_norm == new_norm,
                             original_timestamp_normalized_sha256=old_norm,
                             relinked_timestamp_normalized_sha256=new_norm)
            print(key, 'saved/relinked .text equal:', exact_text, flush=True)
    comparisons = {}
    for mode in ('gc', 'no_gc'):
        comparisons[mode] = {}
        for artifact in ('support.o', mode+'_stock_runtime'):
            paths = [SNAPSHOTS/(label+'_v2')/artifact for label in ('baseline', 'candidate')]
            paths = [next(p.glob('*.o')) if p.is_dir() else p for p in paths]
            blobs = [p.read_bytes() for p in paths]
            assert all(struct.unpack_from('<H', b)[0] == 0x8664 for b in blobs)
            normalized = [b[:4]+bytes(4)+b[8:] for b in blobs]
            comparisons[mode][artifact] = dict(coff_timestamp_normalized_equal=normalized[0] == normalized[1],
                                               normalized_sha256=[sha(b) for b in normalized])
        for name in WANTED:
            left = rows['baseline_'+mode]['functions'][name]
            right = rows['candidate_'+mode]['functions'][name]
            comparisons[mode][name] = dict(object_code_equal=left['object_code_sha256'] == right['object_code_sha256'],
                                           relocations_equal=left['relocations'] == right['relocations'],
                                           saved_executable_code_equal=left['saved_executable_code_sha256'] == right['saved_executable_code_sha256'])
            a = (out/('baseline_'+mode+'-'+name+'.optimized.ll')).read_text().splitlines(True)
            b = (out/('candidate_'+mode+'-'+name+'.optimized.ll')).read_text().splitlines(True)
            (out/(mode+'-'+name+'.diff')).write_text(''.join(difflib.unified_diff(a, b, 'baseline', 'candidate')))
            a = (out/('baseline_'+mode+'-'+name+'.canonical.ll')).read_text().splitlines(True)
            b = (out/('candidate_'+mode+'-'+name+'.canonical.ll')).read_text().splitlines(True)
            (out/(mode+'-'+name+'.canonical.diff')).write_text(''.join(difflib.unified_diff(a, b, 'baseline', 'candidate')))
    for path, expected in inputs.items():
        assert sha((ROOT/path).read_bytes()) == expected, 'Input changed: '+path
    (out/'summary.json').write_text(json.dumps(rows, indent=2)+'\n')
    (out/'comparisons.json').write_text(json.dumps(comparisons, indent=2)+'\n')
    (out/'inputs.json').write_text(json.dumps(inputs, indent=2)+'\n')
    outputs = {str(p.relative_to(out)): sha(p.read_bytes()) for p in sorted(out.iterdir()) if p.is_file()}
    (out/'outputs.json').write_text(json.dumps(outputs, indent=2)+'\n')


if __name__ == '__main__':
    main()
