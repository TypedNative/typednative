"""Host-only test harness. The installed manager has no Python dependency."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent


def exercise(manager, signed, work):
    prefix = work / "sdk space"
    tn = prefix / "sdk/bin" / ("tn.exe" if os.name == "nt" else "tn")
    env = dict(os.environ, TN_DAEMON="0", TN_RUNTIME_CACHE_DIR=str(work / "rt"),
               TN_INCR_DIR=str(work / "incr"))

    def run(*args, fail=False):
        result = subprocess.run(args, cwd=work, env=env, capture_output=True, text=True, timeout=240)
        if result.returncode != (2 if fail else 0):
            raise RuntimeError((args, result.stdout, result.stderr))
        return result.stdout.strip()

    def setup(action, *args, **kwargs):
        return run(manager, action, "--prefix", prefix, *args, **kwargs)

    setup("install", "--offline", signed, "--version", "v0.0.1", "--no-path")
    assert run(tn, "--version") == "tn 0.0.1"
    assert json.loads(run(tn, "doctor", "--json"))["ok"]
    run(tn, "sdk", "uninstall", "0.0.1", fail=True)
    for name in ("SHA256SUMS.minisig", "SHA256SUMS", "verified.json", "v0.0.1.tag"):
        with tempfile.TemporaryDirectory(dir=work) as tmp:
            for item in ("SHA256SUMS.minisig", "SHA256SUMS", "verified.json", "v0.0.1.tag"):
                shutil.copyfile(signed / item, Path(tmp) / item)
            path = Path(tmp) / name
            content = path.read_bytes()
            at = content.index(b"\n") + 5 if name.endswith(".minisig") else 1
            path.write_bytes(content[:at] + bytes([content[at] ^ 1]) + content[at+1:])
            run(tn, "sdk", "update", "0.0.1", "--offline", tmp, fail=True)
    # Re-create the single-SDK receipt and migrate without fetching anything.
    first = work / "first"
    prefix.rename(first)
    old = first / "versions/0.0.1"
    prefix.mkdir()
    (old / "sdk").rename(prefix / "sdk")
    record = json.loads((old / "receipt.json").read_bytes())
    record.update(prefix=str(prefix), path=False)
    (prefix / "receipt.json").write_text(json.dumps(record))
    setup("migrate")
    # Simulated format 2 manager and an older, inactive SDK for rollback.
    state = json.loads((prefix / "receipt.json").read_bytes())
    state["format"] = 2
    tn.write_bytes(b"old launcher")
    state["files"][tn.relative_to(prefix).as_posix()] = hashlib.sha256(tn.read_bytes()).hexdigest()
    (prefix / "receipt.json").write_text(json.dumps(state))
    backup = prefix / "versions/0.0.0"
    (backup / "sdk/bin").mkdir(parents=True)
    (backup / "sdk/bin" / tn.name).write_bytes(b"inactive fixture")
    manifest = json.dumps({"sha256": {"bin/" + tn.name: hashlib.sha256(b"inactive fixture").hexdigest()}}).encode()
    (backup / "sdk/phase63.json").write_bytes(manifest)
    (backup / "receipt.json").write_text(json.dumps(dict(tag="v0.0.0", revision="0"*40,
                                                        manifest=hashlib.sha256(manifest).hexdigest())))
    setup("migrate")
    setup("migrate")
    run(tn, "sdk", "use", "0.0.0")
    assert json.loads(run(tn, "sdk", "list", "--json"))["active"] == "0.0.0"
    run(tn, "sdk", "uninstall", "0.0.1")
    run(tn, "sdk", "update", "0.0.1", "--offline", signed)
    run(tn, "sdk", "update", "0.0.0", "--offline", signed, fail=True)
    run(tn, "sdk", "use", "0.0.0")
    assert run(tn, "+0.0.1", "--version") == "tn 0.0.1"
    run(tn, "sdk", "use", "0.0.1")
    run(tn, "sdk", "uninstall", "0.0.0")
    project = work / "package.tn.json"
    project.write_text('{"sdk":"1.2.3"}')
    run(tn, "--version", fail=True)
    assert run(tn, "+0.0.1", "--version") == "tn 0.0.1"
    project.unlink()
    for opt in ("-O0", "-O2"):
        for gc in ([], ["--no-gc"]):
            out = work / "hello.exe"
            run(tn, "build", HERE / "runtime.tn", opt, *gc, "-o", out)
            assert run(out) == "ok"
            print("passed", opt, *gc, flush=True)
    extra = prefix / "versions/0.0.1/sdk/keep"
    extra.touch()
    setup("uninstall", fail=True)
    extra.unlink()
    setup("uninstall")
    assert not prefix.exists()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manager", type=Path)
    parser.add_argument("offline", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        exercise(args.manager.resolve(), args.offline.resolve(), Path(tmp).resolve())
