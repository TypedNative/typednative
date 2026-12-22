"""Build only the batch2 GC layout diagnostic; never execute its native images.

python projects/performance/owner_isolation/inspect_gc_layout.py
Uses a fresh reports/owner-isolation/assembly/batch-gc-layout directory.
"""
import hashlib
import json
from pathlib import Path
import re
import runpy
import subprocess

HERE = Path(__file__).resolve().parent
BASE = runpy.run_path(str(HERE/'inspect.py'))
ROOT, LLVM, FLAGS = (BASE[k] for k in ('ROOT', 'LLVM', 'FLAGS'))


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    out = ROOT/'reports/owner-isolation/assembly/batch-gc-layout'
    out.mkdir(parents=True, exist_ok=False)
    batch = HERE/'target/batch2'
    manifest_path = batch/'manifest.json'
    manifest = json.loads(manifest_path.read_text())
    owner, reference = (manifest['bins'][key] for key in ('both-gc-stock', 'drop-gc-stock'))
    inputs = {}
    for entry in (owner, reference):
        for field in ('exe', 'ir', 'runtime', 'helper'):
            path = entry[field]
            inputs[path] = sha(path)
            assert inputs[path] == manifest['hashes'][path], path
    for path in (Path(__file__).resolve(), HERE/'inspect.py', manifest_path):
        inputs[str(path)] = sha(path)
    # The independent stock inspection already compiled the reference object.
    reference_object = ROOT/'reports/owner-isolation/assembly/batch2-stock/drop-gc-stock.obj'
    inputs[str(reference_object)] = sha(reference_object)
    commands = []

    def run(argv, log):
        cmd = [str(LLVM/'clang.exe'), *map(str, argv)]
        result = subprocess.run(cmd, cwd=ROOT, capture_output=True, timeout=180)
        (out/log).write_bytes(result.stdout+result.stderr)
        commands.append(dict(argv=cmd, cwd=str(ROOT), exit=result.returncode, log=log))
        (out/'commands.json').write_text(json.dumps(commands, indent=2)+'\n')
        assert result.returncode == 0, log

    def link(obj, entry, stem):
        exe = out/(stem+'.exe')
        mapfile = out/(stem+'.map')
        run([obj, entry['runtime'], *FLAGS, entry['helper'], '-o', exe,
             '-Wl,/map:'+str(mapfile)], stem+'-link.log')
        mapping = {name: int(va, 16) for name, va in re.findall(
            r'^\s+[0-9a-fA-F]{4}:[0-9a-fA-F]{8}\s+(\S+)\s+([0-9a-fA-F]{16})\b',
            mapfile.read_text(), re.M)}
        return exe, mapping

    def assemble(source, stem):
        obj = out/(stem+'.obj')
        run(['-cc1as', '-triple', 'x86_64-pc-windows-msvc19.44.35230', '-filetype', 'obj',
             '-target-cpu', 'x86-64', '-tune-cpu', 'generic', '-target-feature', '+fast-15bytenop',
             '-mincremental-linker-compatible', source, '-o', obj], stem+'-assemble.log')
        return obj

    original_s = out/'both-gc-stock-emitted.s'
    run([owner['ir'], *FLAGS, '-S', '-o', original_s], 'emit-assembly.log')
    text = original_s.read_text()
    adjustments = []
    def preserve_rex(match):
        register = int(match[1])
        adjustments.append(register)
        return '.byte 0x49, 0xff, 0x'+format(0xe0+register-8, '02x')
    text = re.sub(r'rex64 jmpq\s+\*%r(8|9|10|11|12|13|14|15)\b', preserve_rex, text)
    roundtrip_s = out/'both-gc-stock-roundtrip.s'
    roundtrip_s.write_text(text)
    roundtrip_obj = assemble(roundtrip_s, 'both-gc-stock-roundtrip')
    roundtrip_exe, owner_map = link(roundtrip_obj, owner, 'both-gc-stock-roundtrip')
    saved_sections, saved_normalized = BASE['pe'](Path(owner['exe']))
    rebuilt_sections, rebuilt_normalized = BASE['pe'](roundtrip_exe)
    assert saved_sections['.text'] == rebuilt_sections['.text']
    assert saved_normalized == rebuilt_normalized, 'Roundtrip is not the original binary'
    reference_exe, reference_map = link(reference_object, reference, 'drop-gc-stock-map')
    ref_sections, ref_normalized = BASE['pe'](Path(reference['exe']))
    mapped_sections, mapped_normalized = BASE['pe'](reference_exe)
    assert ref_sections['.text'] == mapped_sections['.text'] and ref_normalized == mapped_normalized
    none_sections, none_normalized = BASE['pe'](Path(manifest['bins']['none-gc-stock']['exe']))
    assert none_sections['.text'] == ref_sections['.text'] and none_normalized == ref_normalized
    gap = reference_map['tn_f143']-owner_map['tn_f143']
    assert gap == 48, gap
    marker = '\t.p2align\t4\ntn_f143:'
    assert text.count(marker) == 1
    padded_s = out/'both-gc-stock-pad48.s'
    padded_s.write_text(text.replace(marker, '\t.space 48, 0x90\n'+marker, 1))
    padded_obj = assemble(padded_s, 'both-gc-stock-pad48')
    padded_exe, padded_map = link(padded_obj, owner, 'both-gc-stock-pad48')
    raw, relocs = BASE['coff_text'](roundtrip_obj)
    padded, padded_relocs = BASE['coff_text'](padded_obj)
    insertion = owner_map['tn_f143']-0x140001000-8
    assert raw[insertion:insertion+8] == bytes.fromhex('0f 1f 84 00 00 00 00 00')
    assert padded[insertion:insertion+48] == b'\x90'*48
    assert padded[:insertion]+padded[insertion+48:] == raw
    assert [(a-48 if a >= insertion+48 else a, name, kind) for a, name, kind in padded_relocs] == relocs
    mismatches = {name: [reference_map[name], address] for name, address in padded_map.items()
                  if name in reference_map and address != reference_map[name]}
    assert not mismatches, mismatches
    metadata = dict(re.findall(r'!DISubprogram\(name: "(factory|main|fill|audit)", linkageName: "([^"]+)"',
                               Path(owner['ir']).read_text()))
    restored = {name: padded_map[symbol] for name, symbol in metadata.items()}
    restored['or_now'] = padded_map['or_now']
    for path, digest in inputs.items():
        assert sha(path) == digest, path
    result = dict(exe=str(padded_exe), exe_sha256=sha(padded_exe), diagnostic_only=True,
                  benchmark_executions=0, padding_bytes=48, insertion_object_offset=insertion,
                  roundtrip_saved_text_equal=True, roundtrip_normalized_image_equal=True,
                  reference_map_saved_text_equal=True, reference_none_normalized_equal=True,
                  object_text_equal_after_removing_padding=True,
                  object_relocations_equal_after_address_adjustment=True,
                  baseline_map_mismatches=mismatches, restored_vas=restored,
                  serialization_rex_registers=adjustments, inputs=inputs,
                  padded_sections=BASE['pe'](padded_exe)[0])
    (out/'manifest.json').write_text(json.dumps(result, indent=2)+'\n')
    outputs = {p.name: sha(p) for p in sorted(out.iterdir()) if p.is_file()}
    (out/'outputs.json').write_text(json.dumps(outputs, indent=2)+'\n')
    print('READY: GC pad48 compile/link and all identity/address proofs complete; no native execution.')
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
