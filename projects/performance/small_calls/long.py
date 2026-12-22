"""Supplement the retained short-clock cohort using the same frozen binaries.

Only the opaque runtime round input changes from32 to4096; no build or timing
observation is overwritten. Run serially after gates/preparation have finished.
"""
import importlib.util
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('small_calls', HERE / 'run.py')
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)
origin = HERE / 'target/prepared/manifest.json'
out = HERE / 'target/long'
out.mkdir(exist_ok=False)
manifest = json.loads(origin.read_text())
manifest['hashes'][str(Path(__file__).resolve())] = bench.sha(Path(__file__))
manifest['hashes'][str(origin.resolve())] = bench.sha(origin)
manifest['measurement'] = dict(n=4097, rounds=4096,
    origin_manifest=str(origin.resolve()),
    reason='Initial32-round clocks were tens of microseconds with noisy identical-code controls; retain them and supplement durations.')
(out / 'manifest.json').write_text(json.dumps(manifest, indent=2))
original_execute = bench.execute


def execute_long(destination, key, binary, n, rounds, tag, timed=False, mutate=False):
    assert n == 4097 and rounds == 32 and timed and not mutate
    return original_execute(destination, key, binary, n, 4096, tag, timed, mutate)


bench.execute = execute_long
bench.measure(out)
