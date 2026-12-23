"""Add four pinned TypeNative runtime objects to the Linux provider pack."""
import argparse
from pathlib import Path
import os
import subprocess
import tempfile

from standalone import sha, zig_manifest, zig_runtimes
from sdk_runtime import record


def prepare(args, work):
    folder, rt_pin = args.zig_runtimes
    pins = {name: sha(data) for name, data in zig_runtimes.verify(Path(folder), rt_pin)}
    manifest = work / "manifest.json"
    manifest.write_bytes(zig_manifest(pins))
    if subprocess.check_output([os.environ.get("TN_ZIG", "zig"), "version"], text=True).strip() != zig_runtimes.VERSION:
        raise ValueError("Zig version differs from Linux toolchain")
    env = dict(os.environ, TN_NATIVE_RECORD_ZIG_MANIFEST=str(manifest))
    return record(args, work, env, "linux-gnu", b"\x7fELF\x02\x01")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tn", type=Path, help="trusted host compiler from the target revision")
    parser.add_argument("dest", type=Path)
    parser.add_argument("--providers", nargs=2, required=True, metavar=("DIR", "SHA256"))
    parser.add_argument("--zig-runtimes", nargs=2, required=True, metavar=("DIR", "SHA256"))
    parser.set_defaults(driver="zig", target="x86_64-unknown-linux-gnu")
    args = parser.parse_args()
    args.dest = args.dest.resolve()
    with tempfile.TemporaryDirectory(dir=args.dest.parent) as tmp:
        print(prepare(args, Path(tmp)))
