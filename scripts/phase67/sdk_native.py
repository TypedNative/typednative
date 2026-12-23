"""Install a fresh SDK, exercise both fixtures without overrides and remove it."""
import argparse
import os
from pathlib import Path
import sys
import tempfile
import tarfile

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "phase64")]
from reproduce import LINUX, WINDOWS, package
from lifecycle import change, checked
from install import EXAMPLES, TN
from native_pack import build


def validate(root, binary, pack, pin, work):
    target = WINDOWS if os.name == "nt" else LINUX
    archive = work / "sdk.tar"
    # Stream the old layout to a byte counter rather than writing a second SDK.
    class Counter:
        size = 0

        def write(self, data):
            self.size += len(data)
            return len(data)

    counter = Counter()
    with tarfile.open(fileobj=counter, mode="w|", format=tarfile.GNU_FORMAT) as old:
        info = package(root, binary, target, archive, (pack, pin), baseline=old)
    print("SDK", target, info, flush=True)
    prefix = work / "clean sdk"
    manifest = change(prefix, archive, info["tar"])
    if manifest != info["manifest"]:
        raise ValueError("installed inventory mismatch")
    files = [p.stat() for p in prefix.rglob("*") if p.is_file()]
    unique = {(f.st_dev, f.st_ino): f.st_size for f in files}
    print("SDK bytes", "tar", counter.size, archive.stat().st_size,
          "installed", sum(f.st_size for f in files), sum(unique.values()),
          "shared", len(files) - len(unique), flush=True)
    archive.unlink()
    args = argparse.Namespace(tn=prefix / TN, driver=None, target=None)
    env = {k: v for k, v in os.environ.items() if not k.startswith("TN_")}
    env.update(TN_NATIVE_LOG="1", TN_DAEMON="0", TN_TLS_PERL="missing-perl",
               TN_TLS_MAKE="missing-make")
    for source in (HERE / "runtime.tn", prefix / EXAMPLES / "distribution.tn"):
        for opt in (0, 2):
            for gc in (True, False):
                with tempfile.TemporaryDirectory(dir=work) as cache:
                    build(args, work, dict(env, TN_RUNTIME_CACHE_DIR=cache), source, opt, gc, "installed")
    checked(prefix, manifest)
    change(prefix, current=manifest)
    if prefix.exists():
        raise RuntimeError("uninstall failed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tn", type=Path)
    parser.add_argument("pack", type=Path)
    parser.add_argument("pin")
    parser.add_argument("--root", type=Path, default=HERE.parents[1])
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        validate(args.root, args.tn, args.pack, args.pin, Path(tmp).resolve())
