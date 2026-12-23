"""Add four pinned TypeNative runtime objects to the Linux provider pack."""
import argparse
from pathlib import Path
import os
import shutil
import subprocess
import tempfile

from standalone import digest, sha, validate, zig_manifest, zig_runtimes
from install import native_files
from native_pack import build, publish
from providers import check_paths


def prepare(args, work):
    providers, pin = args.providers
    providers = Path(providers).resolve()
    validate(providers, pin, "linux-gnu")
    if any(line.startswith("object-") for line in (providers / "index").read_text().splitlines()):
        raise ValueError("expected the provider-only input")
    list(native_files(providers, pin))
    folder, rt_pin = args.zig_runtimes
    pins = {name: sha(data) for name, data in zig_runtimes.verify(Path(folder), rt_pin)}
    manifest = work / "manifest.json"
    manifest.write_bytes(zig_manifest(pins))
    if subprocess.check_output([os.environ.get("TN_ZIG", "zig"), "version"], text=True).strip() != zig_runtimes.VERSION:
        raise ValueError("Zig version differs from Linux toolchain")
    log = work / "record"
    log.touch()
    env = dict(os.environ, TN_NATIVE_RECORD=str(log), TN_NATIVE_RECORD_ZIG_MANIFEST=str(manifest),
               TN_RUNTIME_CACHE_DIR=str(work / "rt"), TN_RUNTIME_CACHE="1", TN_DAEMON="0")
    for key in ("TN_NATIVE_DIR", "TN_NATIVE_SHA256", "TN_TOOLCHAIN"):
        env.pop(key, None)
    source = Path(__file__).with_name("runtime.tn").resolve()
    args.tn = args.tn.resolve(strict=True)
    for opt in (0, 2):
        for gc in (True, False):
            build(args, work, env, source, opt, gc, "record")
    stage = work / "combined"
    shutil.copytree(providers, stage)
    publish(log, stage)
    objects = (stage / "index").read_bytes()
    if len(objects.splitlines()) != 4:
        raise ValueError("expected all four runtime variants")
    check_paths(stage.glob("object-*.o"), work)
    for obj in stage.glob("object-*.o"):
        data = obj.read_bytes().replace(b"\\", b"/")
        if not data.startswith(b"\x7fELF\x02\x01") or Path.home().as_posix().encode() in data:
            raise ValueError(f"unexpected ELF object or local user path in {obj.name}")
    (stage / "index").write_bytes((providers / "index").read_bytes() + objects)
    result = digest(stage / "index")
    validate(stage, result, "linux-gnu")
    list(native_files(stage, result))
    stage.rename(args.dest)
    return result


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
