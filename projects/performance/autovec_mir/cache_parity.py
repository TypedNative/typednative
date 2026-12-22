"""Independent fresh/cache build parity, without emit flags or performance runs."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import tempfile

from run import HERE, ROOT, command, digest, execute


def main():
    compiler = ROOT/'reports/autovec-implementation/tn-final.exe'
    pin = digest(compiler)
    parent = HERE/'target/cache_parity'
    parent.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix='run_', dir=parent)).resolve()
    support = out/'support.obj'
    command(['clang', '-O2', '-ffp-contract=off', '-D_CRT_SECURE_NO_WARNINGS', '-c',
             HERE.parent/'native_data/support.c', '-o', support], out/'support-build.log')
    records = []
    for no_gc in [False, True]:
        mode = 'nogc' if no_gc else 'gc'
        directory = out/mode
        directory.mkdir()
        cache = directory/'fresh_incremental'
        assert not cache.exists()
        env = {**os.environ, 'TN_INCR_DIR': str(cache), 'TN_INCR_LOG': '1',
               'TN_TARGET_DIR': str(directory/'build'),
               'TN_RUNTIME_CACHE_DIR': str(directory/'runtime_cache')}
        exe = directory/'program.exe'
        argv = [compiler, 'build', '--backend', 'llvm', '-O2', HERE/'bench.tn',
                '--link', support, '-o', exe, *(['--no-gc'] if no_gc else [])]
        builds = []
        for attempt in ['first', 'second']:
            command(argv, directory/f'{attempt}-build.log', env=env)
            binary_hash = digest(exe)
            shutil.copy2(exe, directory/f'{attempt}.exe')
            rows = execute(exe, 0, 3, directory/f'{attempt}-run.log')
            semantics = [{k: v for k, v in row.items() if k != 'ns'} for row in rows]
            log = (directory/f'{attempt}-build.log').read_text()
            builds.append({'attempt': attempt, 'sha256': binary_hash, 'rows': semantics, 'cache_log': log})
        assert builds[0]['sha256'] == builds[1]['sha256'], mode
        assert builds[0]['rows'] == builds[1]['rows'], mode
        # The log is evidence that the no-emit path was actually reused, not
        # merely two equivalent clean builds. Spellings come from incr::Cache.
        assert 'hit' in builds[1]['cache_log'].lower(), builds[1]['cache_log']
        record = {'mode': mode, 'command': list(map(str, argv)), 'environment':
                  {k: v for k, v in env.items() if k.startswith('TN_')}, 'builds': builds}
        records.append(record)
        (out/'results.json').write_text(json.dumps({'compiler_sha256': pin,
            'source_sha256': digest(HERE/'bench.tn'), 'records': records}, indent=2))
        print('PASS', mode, 'fresh/cache hashes and full-field results; logs:', directory, flush=True)
    assert digest(compiler) == pin, 'Pin changed during parity validation'
    print(out)


if __name__ == '__main__':
    main()
