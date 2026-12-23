"""Compare signed local installs of the same TAR. Use trusted rehearsal inputs only."""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from release import TARGETS, digest, require
from guest import Payload, sdk_guest

ORDER = ("plain", "packed", "packed", "plain", "plain", "packed")
META = ("verified.json", "SHA256SUMS", "SHA256SUMS.minisig", "v0.0.2.tag")


def inputs(args):
    target = TARGETS[1 if args.vm else 0]
    exe = "tn-sdk-0.0.2-" + ("linux-x64" if args.vm else "windows-x64.exe")
    files = {}
    identity = []
    for label, folder in [("plain", args.plain), ("packed", args.packed)]:
        report = json.loads((folder / META[0]).read_bytes())
        info = report["targets"][target]
        archive = folder / (f"tn-0.0.2-{target}.tar" + (".zst" if label == "packed" else ""))
        require(digest(archive) == info["zstd" if label == "packed" else "tar"], "unexpected archive")
        require(digest(folder / exe) == info["manager"], "wrong manager")
        identity.append((report["revision"], info["manager"], info["tar"], info["manifest"], info["bytes"]))
        files[label] = [folder / name for name in META] + [archive]
    require(identity[0] == identity[1], "benchmark requires identical manager, TAR and revision")
    return args.packed / exe, files


def windows(args, exe):
    env = {k: v for k, v in os.environ.items() if not k.startswith("TN_")}
    with tempfile.TemporaryDirectory(dir=args.log.parent) as temp, args.log.open("w") as log:
        work = Path(temp).resolve()
        env.update(PATH=os.path.join(os.environ["SystemRoot"], "System32"), TN_DAEMON="0",
                   TN_RUNTIME_CACHE_DIR=str(work / "rt"), TN_INCR_DIR=str(work / "inc"))
        prefix = work / "managed sdk"
        for name in ORDER:
            cmd = [exe, "install", "--version", "0.0.2", "--prefix", prefix,
                   "--offline", getattr(args, name).resolve(), "--no-path"]
            start = time.perf_counter_ns()
            subprocess.run(cmd, check=True, cwd=work, stdout=log, stderr=subprocess.STDOUT,
                           env=env, timeout=300)
            elapsed = time.perf_counter_ns() - start
            print("sample", name, elapsed, file=log, flush=True)
            tn = prefix / "sdk/bin/tn.exe"
            require(subprocess.check_output([tn, "--version"], cwd=work, env=env).strip() == b"tn 0.0.2",
                    "wrong installed version")
            subprocess.run([exe, "uninstall", "--prefix", prefix], cwd=work, env=env, check=True)
            require(not prefix.exists(), "uninstall failed")


def linux(args, exe, files):
    script = ["set -eu", "cd /gate", "mkdir plain packed"]
    payload = [Payload("manager", exe.read_bytes())]
    for label, paths in files.items():
        for path in paths:
            payload.append(Payload(label + path.name, path.read_bytes()))
            script.append(f"mv {label}{path.name} {label}/{path.name}")
    script.append("""export HOME=/tmp TN_DAEMON=0 TN_RUNTIME_CACHE_DIR=/tmp/rt TN_INCR_DIR=/tmp/inc
prefix='/tmp/managed sdk'
for name in """ + " ".join(ORDER) + """; do
    start=$(date +%s%N)
    ./manager install --version 0.0.2 --prefix "$prefix" --offline "/gate/$name" --no-path >/tmp/result
    end=$(date +%s%N)
    cat /tmp/result
    echo sample "$name" "$((end-start))"
    test "$("$prefix/sdk/bin/tn" --version)" = "tn 0.0.2"
    ./manager uninstall --prefix "$prefix"
    test ! -e "$prefix"
done
""")
    payload.append(Payload("run.sh", "\n".join(script).encode()))
    with sdk_guest(args.vm, payload, args.whpx) as cmd, args.log.open("wb") as log:
        subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, check=True, timeout=1200)
    require("TN_VM_EXIT=0" in args.log.read_text(errors="replace").splitlines(), "failed Linux install")


def summarize(lines):
    samples = [line.split() for line in lines if line.startswith("sample ")]
    require(tuple(s[1] for s in samples) == ORDER, "incomplete benchmark")
    for name in ("plain", "packed"):
        times = [int(ns) / 1e9 for _, mode, ns in samples if mode == name]
        require(min(times) > 0, "invalid timing")
        print(name, times, "median seconds", statistics.median(times))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("plain", "packed", "log"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--vm", type=Path)
    parser.add_argument("--whpx", action="store_true")
    parser.add_argument("--packed-first", action="store_true",
                        help="reverse the sequence for a second run with cold caches")
    args = parser.parse_args()
    if args.packed_first:
        ORDER = ORDER[::-1]
    exe, files = inputs(args)
    if args.vm:
        linux(args, exe, files)
    elif os.name == "nt":
        windows(args, exe.resolve())
    else:
        parser.error("use --vm to run the Linux gate")
    summarize(args.log.read_text(errors="replace").splitlines())
