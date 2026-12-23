"""Paired cold-cache benchmark of the I6 runtime against native compilation."""
import argparse
import hashlib
import os
from pathlib import Path
import statistics
import tempfile

from native_pack import build


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("tn", type=Path)
    p.add_argument("package", type=Path)
    p.add_argument("pin", help="trusted digest printed during packaging")
    p.add_argument("--driver")
    p.add_argument("--samples", type=int, default=3)
    args = p.parse_args()
    args.tn = args.tn.resolve(strict=True)
    args.target = None
    root = args.package.resolve()
    if args.samples < 1 or hashlib.sha256((root / "index").read_bytes()).hexdigest() != args.pin:
        p.error("invalid sample count or pin")
    source = Path(__file__).resolve().with_name("runtime.tn")
    env = dict(os.environ, TN_DAEMON="0", TN_RUNTIME_CACHE="1", TN_NATIVE_LOG="1")
    for key in ("TN_NATIVE_DIR", "TN_NATIVE_RECORD", "TN_NATIVE_SHA256"):
        env.pop(key, None)
    with tempfile.TemporaryDirectory() as folder:
        for opt in (0, 2):
            for gc in (True, False):
                times = {"source": [], "packed": []}
                for sample in range(args.samples):
                    for stage in (list(times) if sample % 2 == 0 else reversed(times)):
                        with tempfile.TemporaryDirectory(dir=folder) as cache:
                            settings = dict(env, TN_RUNTIME_CACHE_DIR=cache)
                            if stage == "packed":
                                settings.update(TN_NATIVE_DIR=str(root), TN_NATIVE_SHA256=args.pin)
                            times[stage].append(build(args, folder, settings, source, opt, gc, stage))
                            if bool(list(Path(cache).glob("*.o"))) != (stage == "source"):
                                raise RuntimeError("unexpected runtime cache contents")
                before, after = map(statistics.median, times.values())
                print(f"O{opt} GC={gc} median {before:.4f}s -> {after:.4f}s "
                      f"({100 * (after / before - 1):+.1f}%)", flush=True)


if __name__ == "__main__":
    main()
