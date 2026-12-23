"""Profile the nine measured 4 MiB windows separately from uninstrumented timing."""
import argparse
import os
from pathlib import Path
import statistics
import subprocess

from bench_tls import HERE, exchange, source


def marked():
    text = source().decode()
    begin = "let start = std.time.Instant.now();"
    end = "let closed ="
    if text.count(begin) != 2 or text.count(end) != 1:
        raise ValueError("review benchmark boundaries")
    return ('extern(native) function tn_tls_bench_mark(start: i64): void;\n'
            + text.replace(begin, 'if (round == 1) { tn_tls_bench_mark(1); }\n        ' + begin, 1)
            .replace(end, 'if (bulk) { tn_tls_bench_mark(0); }\n    ' + end)).encode()


def counters(lines, mode, check):
    line, = [l for l in lines if l.startswith("bulk_stats ")]
    allocations, size, blocks, copies, volume, cycles, ns = map(int, line.split()[1:])
    if allocations <= 0 or size <= 0 or copies <= 0 or volume < 36 * 1024**2:
        raise ValueError("missing allocation or copy instrumentation")
    if mode == "owned" and (cycles or ns):
        raise ValueError("unexpected collection without GC")
    if check and blocks:
        raise ValueError(f"steady-state TLS allocated {blocks} 16 KiB buffers")
    return line


def run(tn, work, check):
    env = {k: v for k, v in os.environ.items() if not k.startswith("TN_")}
    env.update(TN_DAEMON="0", TN_NATIVE_LOG="1", TN_TLS_PROFILE="asm",
               TN_RUNTIME_CACHE_DIR=str(work / "rt"), TN_INCR_DIR=str(work / "inc"),
               PATH=os.path.join(os.environ["SystemRoot"], "System32"))
    adapter = work / "probe.exe"
    subprocess.run(["rustc", "--edition", "2021", HERE / "tls_probe.rs", "-o", adapter], check=True)
    for probe in (False, True):
        current = env.copy()
        if probe:
            current.update(TN_LLVM_MINGW=str(adapter), TN_GC_PROFILE="1",
                           TN_PROBE_CC=str(tn.parent / "native/windows-gnu/bin/clang-23.exe"))
        src = work / ("marked.tn" if probe else "plain.tn")
        src.write_bytes(marked() if probe else source())
        for mode in ("gc", "owned"):
            flags = [] if mode == "gc" else ["--no-gc"]
            exe = work / f"{src.stem}-{mode}.exe"
            result = subprocess.run([tn, "build", src, "-O2", *flags, "-o", exe],
                                    cwd=work, env=current, capture_output=True, text=True, timeout=300)
            if result.returncode or "native-pack hit tls-asm-" not in result.stderr:
                raise RuntimeError(result.stdout + result.stderr)
            for trial in range(3):
                with (work / "server.err").open("w") as server, (work / "client.err").open("w") as client:
                    text = exchange(exe, work, current, server, client)
                if text.splitlines()[-1:] != ["complete"]:
                    raise RuntimeError(text)
                if not probe:
                    times = [int(l.split()[1]) for l in text.splitlines() if l.startswith("bulk ")]
                    if len(times) != 9:
                        raise ValueError(text)
                    print(mode, trial, "MiB/s", 4e9 / statistics.median(times), flush=True)
                else:
                    for side in ("client", "server"):
                        lines = (work / f"{side}.err").read_text().splitlines()
                        line = counters(lines, mode, check)
                        print(mode, trial, side, line, flush=True)
        src.unlink()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tn", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--check", action="store_true", help="reject per-record 16 KiB allocations")
    args = parser.parse_args()
    args.work.mkdir(parents=True)
    run(args.tn.resolve(strict=True), args.work.resolve(), args.check)
