"""Build a 2x2 diagnostic compiler matrix without editing the working checkout."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[3]
OUT = ROOT / 'reports/owner-isolation'
SOURCE = OUT / 'compiler-source'
TARGET = OUT / 'compiler-target'
# HEAD advances when the safety correction is committed. Keep its negative
# control anchored to the actual historical implementation, not the new HEAD.
DROP_BASELINE = 'be60071d'


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    if SOURCE.exists() or (OUT / 'variants.json').exists():
        raise SystemExit('Refusing to replace isolated source or compiler evidence.')
    OUT.mkdir(parents=True, exist_ok=True)
    paths = subprocess.check_output(
        ['git', 'ls-files', '-z', '--cached', '--others', '--exclude-standard'], cwd=ROOT
    ).decode('utf-8').split('\0')
    copied = {}
    for name in sorted(set(paths)):
        if not name or name.split('/')[0] in ('projects', 'reports', 'tools'):
            continue
        src = ROOT / name
        if not src.is_file():
            continue
        dest = SOURCE / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, dest)
        copied[name] = sha(dest)
    (OUT / 'compiler-source-manifest.json').write_text(json.dumps(copied, indent=2), encoding='utf-8')
    storage = SOURCE / 'crates/analyses/src/mir_storage.rs'
    drops = SOURCE / 'crates/analyses/src/mir_drops.rs'
    current_storage = storage.read_text(encoding='utf-8')
    current_drop = drops.read_bytes()
    old_drop = subprocess.check_output(
        ['git', 'show', DROP_BASELINE+':crates/analyses/src/mir_drops.rs'], cwd=ROOT
    )
    assert hashlib.sha256(old_drop).hexdigest() == 'fa71bd4f4c2e49f69587d5ed78a95ac7fa91c7a93c365596a5ff30ab6d165c02'
    needle = 'let owner_return_body = owners.is_some_and(|o| o.eligible_body(mir, body, check));'
    assert current_storage.count(needle) == 1
    env = {**os.environ, 'CARGO_TARGET_DIR': str(TARGET)}
    pins = {}
    for name, fix, placement in [('none', False, False), ('drop', True, False),
                                  ('owner', False, True), ('both', True, True)]:
        storage.write_text(current_storage if placement else current_storage.replace(
            needle, needle.replace('= owners', '= false && owners')), encoding='utf-8')
        drops.write_bytes(current_drop if fix else old_drop)
        cmd = ['cargo', 'build', '--offline', '-p', 'driver', '--manifest-path', str(SOURCE/'Cargo.toml')]
        log = OUT / (name+'-compiler-build.log')
        with log.open('w', encoding='utf-8') as stream:
            p = subprocess.run(cmd, cwd=SOURCE, env=env, stdout=stream, stderr=subprocess.STDOUT, timeout=900)
        log.with_suffix('.exit').write_text(str(p.returncode), encoding='utf-8')
        if p.returncode:
            raise RuntimeError(f'Compiler {name}: see {log}')
        exe = OUT / (name+'.exe')
        shutil.copyfile(TARGET/'debug/tn.exe', exe)
        overlay = OUT / (name+'-source')
        overlay.mkdir()
        shutil.copyfile(storage, overlay/'mir_storage.rs')
        shutil.copyfile(drops, overlay/'mir_drops.rs')
        pins[name] = {'compiler': str(exe), 'sha256': sha(exe), 'drop_fix': fix,
                      'owner_placement': placement,
                      'storage_sha256': sha(storage), 'drops_sha256': sha(drops)}
        (OUT/'variants-progress.json').write_text(json.dumps(pins, indent=2), encoding='utf-8')
        print(name, pins[name]['sha256'], flush=True)
    # The diagnostic sources are a copy. Verify that building controls did not
    # alter any corresponding file in the user's checkout.
    assert all(sha(ROOT/name) == digest for name, digest in copied.items())
    (OUT/'variants.json').write_text(json.dumps(pins, indent=2), encoding='utf-8')


if __name__ == '__main__':
    main()
