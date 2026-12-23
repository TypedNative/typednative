"""Cold SDK/project caches on native Windows. The OS file cache is not flushed."""
import argparse
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
from threading import Timer
from time import perf_counter_ns

from guest import inputs


def measure(work, folder, installer, out):
    work = work.resolve()
    env = {k: v for k, v in os.environ.items() if not k.startswith("TN_") and
           k not in {"LIB", "LIBPATH", "INCLUDE", "VSINSTALLDIR"}}
    env.update(PATH=str(Path(os.environ["SystemRoot"]) / "System32"), TEMP=str(work), TMP=str(work),
               TN_DAEMON="0", TN_RUNTIME_CACHE_DIR=str(work / "rt"), TN_INCR_DIR=str(work / "inc"))
    prefix = work / "managed sdk"
    tn = prefix / "sdk/bin/tn.exe"
    opts = dict(cwd=work, env=env, timeout=300, check=True, text=True, errors="replace")
    cmd = [installer, "install", "--version", "0.0.2", "--prefix", prefix,
           "--no-path", "--offline", folder]
    out.flush()
    start = perf_counter_ns()
    activated = None
    with subprocess.Popen(cmd, cwd=work, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True, errors="replace") as proc:
        timer = Timer(300, proc.kill)
        timer.start()
        try:
            for line in proc.stdout:
                if line.startswith("SDK launcher "):
                    activated = perf_counter_ns()
                out.write(line)
        finally:
            timer.cancel()
        if proc.wait(timeout=5):
            raise RuntimeError("installation failed, see log")
    end = perf_counter_ns()
    if activated is None:
        raise RuntimeError("missing SDK activation marker")
    out.flush()
    subprocess.run([tn, "init", "hello"], stdout=out, stderr=subprocess.STDOUT, **opts)
    opts["cwd"] = work / "hello"
    first = perf_counter_ns()
    run = subprocess.run([tn, "run"], capture_output=True, **opts)
    done = perf_counter_ns()
    if run.stdout.strip() != "Hello, TypedNative":
        raise RuntimeError(run.stdout)
    print("sample", activated-start, end-activated, end-start, done-first, file=out, flush=True)
    opts["cwd"] = work
    subprocess.run([installer, "uninstall", "--prefix", prefix], stdout=out, stderr=subprocess.STDOUT, **opts)
    if prefix.exists():
        raise RuntimeError("uninstall failed")
    return [(activated-start)/1e9, (end-activated)/1e9, (end-start)/1e9, (done-first)/1e9,
            (end-start+done-first)/1e9]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("rehearsal", "release", "log"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--rounds", type=int, default=3)
    parser.set_defaults(linux=None)
    args = parser.parse_args()
    if args.rounds < 1 or os.name != "nt":
        parser.error("requires Windows and a positive round count")
    files = list(inputs(args))
    installer, = [p for p in files if p.suffix == ".exe"]
    samples = []
    for i in range(1, 1 + args.rounds):
        with tempfile.TemporaryDirectory(dir=args.log.parent) as tmp, args.log.with_name(
                f"{args.log.stem}-{i}.log").open("w") as log:
            samples.append(measure(Path(tmp), args.release.resolve(), installer.resolve(), log))
            print("activation, doctor, install, run, combined", samples[-1], flush=True)
    print("medians", [statistics.median(row) for row in zip(*samples)])
