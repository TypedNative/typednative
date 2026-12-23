"""Compare both standalone TLS providers using two processes on loopback."""
import argparse
from itertools import product
from collections import defaultdict
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from provider_gate import HERE, tls_prelude
from standalone_linux import Payload, SETUP, digest, sdk_guest


LINUX = b"""
for opt in -O0 -O2; do
    for mode in gc owned; do
        flags=''
        if test "$mode" = owned; then flags=--no-gc; fi
        for profile in portable asm; do
            echo "build $opt $mode $profile"
            TN_NATIVE_LOG=1 TN_TLS_PROFILE=$profile "$tn" build tls.tn "$opt" $flags -o "/tmp/$profile" 2>/tmp/log || { cat /tmp/log; exit 1; }
            grep "native-pack hit tls-$profile-" /tmp/log
        done
        for trial in 1 2 3; do
            order='portable asm'
            if test "$trial" = 2; then order='asm portable'; fi
            for profile in $order; do
                echo "sample $opt $mode $profile $trial"
                : >/tmp/server
                "/tmp/$profile" >/tmp/server &
                pid=$!
                for tick in $(seq 1 200); do
                    test -s /tmp/server && break
                    sleep 0.05
                done
                port=$(head -1 /tmp/server)
                test -n "$port"
                "/tmp/$profile" "$port" >/tmp/client
                wait "$pid"
                test "$(tail -1 /tmp/server)" = complete
                test "$(tail -1 /tmp/client)" = complete
                cat /tmp/client
            done
        done
    done
done
"""


def source():
    return (tls_prelude() + (HERE / "bench_tls.tn").read_text()).encode()


def linux_guest(args, script, payloads):
    info = json.loads(args.archive.with_suffix(".json").read_bytes())
    if digest(args.archive) != info["tar"] or digest(args.manager) != info["manager"]:
        raise ValueError("changed SDK input")
    files = [Payload("sdk.tar", args.archive.read_bytes()), Payload("tn-sdk", args.manager.read_bytes()),
             *payloads, Payload("run.sh", SETUP + script)]
    with sdk_guest(args.vm, files, args.whpx) as cmd:
        with args.log.open("wb") as log:
            subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, check=True, timeout=3600)
    if "TN_VM_EXIT=0" not in args.log.read_text(errors="replace").splitlines():
        raise RuntimeError("Linux matrix failed")


def linux(args):
    linux_guest(args, LINUX, [Payload("tls.tn", source())])


def exchange(exe, work, env, server_err=None, client_err=None):
    capture = work / "server.log"
    with capture.open("wb") as stream, subprocess.Popen(
            [exe], cwd=work, stdout=stream, stderr=server_err, env=env) as server:
        try:
            end = time.monotonic() + 10
            while time.monotonic() < end:
                text = capture.read_bytes()
                if b"\n" in text:
                    break
                if server.poll() is not None:
                    raise RuntimeError("server exited before listening")
                time.sleep(0.01)
            else:
                raise TimeoutError("no TLS listener")
            port = int(text.splitlines()[0])
            client = subprocess.check_output([exe, str(port)], cwd=work, env=env,
                                             text=True, stderr=client_err, timeout=130)
            if server.wait(timeout=10) or capture.read_text().splitlines() != [str(port), "complete"]:
                raise RuntimeError("server exchange failed")
            return client
        finally:
            if server.poll() is None:
                server.kill()


def windows(args):
    tn = args.windows.resolve(strict=True)
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TN_")
           and k.upper() not in ("INCLUDE", "LIB", "LIBPATH", "VSINSTALLDIR")}
    env.update(PATH=os.path.join(os.environ["SystemRoot"], "System32"), TN_DAEMON="0", TN_NATIVE_LOG="1")
    with tempfile.TemporaryDirectory(dir=args.log.resolve().parent) as tmp, args.log.open("w") as log:
        work = Path(tmp)
        env.update(TN_RUNTIME_CACHE_DIR=str(work / "rt"), TN_INCR_DIR=str(work / "inc"))
        (work / "tls.tn").write_bytes(source())
        for opt in ("-O0", "-O2"):
            for mode in ("gc", "owned"):
                flags = [] if mode == "gc" else ["--no-gc"]
                profiles = ("portable", "asm")
                for profile in profiles:
                    exe = work / (profile + ".exe")
                    build = subprocess.run([tn, "build", "tls.tn", opt, *flags, "-o", exe],
                                           env=dict(env, TN_TLS_PROFILE=profile), cwd=work,
                                           capture_output=True, text=True, timeout=300)
                    hit = f"native-pack hit tls-{profile}-"
                    if build.returncode or hit not in build.stderr:
                        raise RuntimeError(build.stdout + build.stderr)
                    print("build", opt, mode, profile, file=log)
                    print(next(line for line in build.stderr.splitlines() if hit in line), file=log)
                for trial in range(1, 4):
                    for profile in profiles if trial != 2 else reversed(profiles):
                        print("sample", opt, mode, profile, trial, file=log)
                        print(exchange(work / (profile + ".exe"), work, env), file=log, end="", flush=True)


def summarize(lines):
    samples = {}
    active = None
    for line in lines:
        fields = line.split()
        if fields[:1] == ["sample"]:
            key = tuple(fields[1:])
            if key in samples or active is not None:
                raise ValueError("duplicate or interrupted sample")
            active = samples[key] = defaultdict(list)
        elif active is not None:
            if line == "complete":
                if {k: len(v) for k, v in active.items()} != {"full": 25, "resume": 25, "bulk": 9}:
                    raise ValueError("incomplete TLS measurements")
                active = None
            else:
                name, ns = fields
                if int(ns) <= 0:
                    raise ValueError("nonpositive time")
                active[name].append(int(ns))
    expected = set(product(("-O0", "-O2"), ("gc", "owned"), ("portable", "asm"), ("1", "2", "3")))
    if active is not None or set(samples) != expected:
        raise ValueError("incomplete matrix")
    for opt, mode, profile in product(("-O0", "-O2"), ("gc", "owned"), ("portable", "asm")):
        runs = [samples[opt, mode, profile, str(i)] for i in range(1, 4)]
        full, resumed, bulk = [statistics.median(statistics.median(r[k]) for r in runs)
                               for k in ("full", "resume", "bulk")]
        print(opt, mode, profile, f"{full/1000:.1f} us {resumed/1000:.1f} us {4e9/bulk:.2f} MiB/s")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    launch = parser.add_mutually_exclusive_group()
    launch.add_argument("--vm", type=Path)
    launch.add_argument("--windows", type=Path, help="installed standalone tn.exe")
    parser.add_argument("--archive", type=Path)
    parser.add_argument("--manager", type=Path)
    parser.add_argument("--whpx", action="store_true")
    args = parser.parse_args()
    if args.vm:
        if not args.archive or not args.manager:
            parser.error("--vm requires --archive and --manager")
        linux(args)
    elif args.windows:
        windows(args)
    summarize(args.log.read_text(errors="replace").splitlines())
