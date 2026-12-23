"""Build the reusable Zig runtime input once, before reproducible SDK staging."""
import argparse
from pathlib import Path
import hashlib
import json
import os
import subprocess
import tempfile

from providers import check_paths

VERSION = "0.17.1"
TARGET = "x86_64-linux-gnu.2.28"
FILES = ("debug-libcompiler_rt.a", "debug-libubsan_rt.a", "release-libcompiler_rt.a")


def verify(path, pin):
    raw = (path / "index.json").read_bytes()
    if hashlib.sha256(raw).hexdigest() != pin:
        raise ValueError("Zig runtime index digest mismatch")
    info = json.loads(raw)
    if (info["target"] != TARGET or info["zig"] != VERSION or set(info["files"]) != set(FILES)
            or set(p.name for p in path.iterdir()) != {*FILES, "index.json"}):
        raise ValueError("unexpected Zig runtime inventory")
    for name in FILES:
        data = (path / name).read_bytes()
        if not data.startswith(b"!<arch>\n") or hashlib.sha256(data).hexdigest() != info["files"][name]:
            raise ValueError(f"Zig runtime digest mismatch: {name}")
        yield name, data


def zig_runtimes(work):
    """Collect just the archives emitted by the pinned driver for each link mode."""
    zig = os.environ.get("TN_ZIG", "zig")
    if subprocess.check_output([zig, "version"], text=True).strip() != VERSION:
        raise ValueError("expected Zig 0.17.1 for the Linux SDK")
    source = work / "probe.c"
    source.write_bytes(b"int main(void) { return 0; }\n")
    for mode, opt in (("debug", "-O0"), ("release", "-O2")):
        cache = work / mode
        env = dict(os.environ, ZIG_LOCAL_CACHE_DIR=str(work / "local"), ZIG_GLOBAL_CACHE_DIR=str(cache))
        subprocess.run([zig, "cc", "-target", TARGET, opt, source,
                        "-o", work / "probe"], cwd=work, env=env, check=True)
        expected = ["libcompiler_rt.a"]
        if mode == "debug":
            expected.append("libubsan_rt.a")
        for name in expected:
            archive, = cache.glob("o/*/" + name)
            dest = work / (mode + "-" + name)
            subprocess.run(["llvm-strip", "--strip-debug", archive, "-o", dest], check=True)
            check_paths([dest], work)
            data = dest.read_bytes()
            if not data.startswith(b"!<arch>\n") or b"\x7fELF\x02\x01" not in data:
                raise ValueError(f"invalid Zig runtime: {name}")
            yield dest.name, data


def build(dest):
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        work = Path(tmp)
        stage = work / "stage"
        stage.mkdir()
        files = {}
        for name, data in zig_runtimes(work):
            (stage / name).write_bytes(data)
            files[name] = hashlib.sha256(data).hexdigest()
        index = json.dumps(dict(target=TARGET, zig=VERSION, files=files), sort_keys=True).encode()
        (stage / "index.json").write_bytes(index)
        pin = hashlib.sha256(index).hexdigest()
        list(verify(stage, pin))
        stage.rename(dest)
    return pin


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dest", type=Path)
    print(build(parser.parse_args().dest.resolve()))
