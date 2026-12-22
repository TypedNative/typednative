"""Compare Pipeline.output_async timer, pipe and process waits in one binary."""
import argparse
from collections import defaultdict
from itertools import dropwhile
import math
import os
from pathlib import Path
from statistics import median
import subprocess
import sys

HERE = Path(__file__).resolve().parent
MODES = ("burst", "stream", "cancel")
STRATEGIES = ("timer", "adaptive", "overlapped", "process-exit", "pidfd")


def build(out, tn):
    """Use Clang's driver override only in the private, uncached runtime build."""
    out.mkdir(parents=True, exist_ok=True)
    suffix = ".exe" if os.name == "nt" else ""
    src = HERE / "bench_pipeline_flow.c"
    obj = out / "probe.o"
    child = out / ("child" + suffix)
    parent = out / ("flow" + suffix)
    subprocess.run(["clang", "-O2", "-DFLOW_CHILD", src, "-o", child], check=True)
    subprocess.run(["clang", "-O2", "-c", src, "-o", obj], check=True)
    overrides = "+-Dtn_os_pipe_read=flow_read +-Dtn_os_pipeline_task=flow_task"
    overrides += " +-Dtn_os_child_poll_c=flow_poll"
    if os.name == "nt":
        overrides += " +-Dtn_os_pipeline_pipe=flow_pipe"
    env = dict(os.environ, TN_TEST_OS_FAULTS="1", TN_RUNTIME_CACHE="0",
               CCC_OVERRIDE_OPTIONS=overrides)
    subprocess.run([tn, "build", "-O2", "--no-gc", src.with_suffix(".tn"),
                    "--link", obj, "-o", parent], env=env, check=True)
    return parent, child


def cases(runs, overlapped=False, process_exit=False, pidfd=False):
    if pidfd:
        pair = (1, 4)
    elif process_exit:
        pair = (2, 3)
    else:
        pair = (1, 2) if overlapped else (0, 1)
    for n in (1, 8, 32):
        for mode in range(len(MODES)):
            for i in range(runs):
                for strategy in (pair if i % 2 == 0 else reversed(pair)):
                    yield n, strategy, mode


def read_sample(lines, case):
    tag, *fields = next(lines).split()
    n, strategy, mode, size, elapsed, tail, cpu, span, launch, *observed = map(int, fields)
    # Historical logs lack lifecycle timestamps. Exit may precede the last
    # buffered bytes, but EOF on both streams necessarily follows them.
    if (observed and (len(observed) != 2 or mode == 2 or observed[0] < 0
                      or max(observed) > tail)) or (strategy in (3, 4) and mode != 2 and not observed):
        raise ValueError("invalid lifecycle timestamps")
    width = (16, 1, 2)[mode]
    if (tag != "flow" or (n, strategy, mode) != case
            or size != n * 4096 * (16, 512, 1)[mode]
            or min(elapsed, span, launch) <= 0 or min(cpu, tail) < 0):
        raise ValueError(f"Invalid sample for {case}: {fields}")
    rows = [list(map(int, next(lines).split())) for _ in range(n)]
    if any(len(row) != width or min(row) < 0 for row in rows):
        raise ValueError(f"Invalid timestamps for {case}")
    return size * 1e9 / elapsed, tail, cpu, span, launch / n, rows, observed


def percentiles(label, items):
    values = sorted(items)
    fmt = "/".join(f"{values[math.ceil(len(values)*p)-1]/1e6:.3f}" for p in (.5, .95, .99))
    return f"{label}[{len(values)}]={fmt}ms"


def report(samples):
    print("latencies: p50/p95/p99, CPU: parent (100% = one core)")
    for n, strategy, mode in sorted(samples, key=lambda k: (k[0], k[2], k[1])):
        data = samples[n, strategy, mode]
        rates, tails, cpus, spans, launches, batches, observations = zip(*data)
        rows = [r for batch in batches for r in batch]
        fields = [str(n), STRATEGIES[strategy], MODES[mode],
                  f"cpu={100*sum(cpus)/sum(spans):.2f}%",
                  f"launch={median(launches)/1e6:.3f}ms",
                  percentiles("first", [r[0] for r in rows])]
        if mode != 2:
            fields += [f"{median(rates)/1e6:.3f}MB/s", f"tail={median(tails)/1e6:.3f}ms"]
            if all(observations):
                eof, exit_at = zip(*observations)
                finish = [t - max(obs) for t, obs in zip(tails, observations)]
                fields += [f"eof={median(eof)/1e6:.3f}ms", f"exit={median(exit_at)/1e6:.3f}ms",
                           f"finish={median(finish)/1e6:.3f}ms"]
        if mode == 0:
            fields.append(percentiles("resumed", [t for r in rows for t in r[1:]]))
        if mode == 2:
            fields.append(percentiles("cancel", [r[1] for r in rows]))
        print(" ".join(fields))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=5)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--build", type=Path, help="build into this scratch directory and run")
    group.add_argument("--prebuilt", type=Path, nargs=2, metavar=("PARENT", "CHILD"))
    group.add_argument("--shell", action="store_true", help="write a Linux guest run.sh to stdout")
    group.add_argument("--read", type=Path, help="read raw output including Linux guest logs")
    parser.add_argument("--tn", type=Path, default=Path("tn"))
    parser.add_argument("--save", type=Path, help="save raw native samples to a new file")
    comparison = parser.add_mutually_exclusive_group()
    comparison.add_argument("--process-exit", action="store_true",
                            help="compare overlapped pipes with timer vs direct process waits")
    comparison.add_argument("--overlapped", action="store_true",
                        help="compare adaptive anonymous pipes to Windows overlapped pipes")
    comparison.add_argument("--pidfd", action="store_true",
                            help="compare adaptive polling to Linux pidfd process waits")
    args = parser.parse_args()
    if args.pidfd and not (args.shell or args.read or sys.platform.startswith("linux")):
        parser.error("--pidfd needs a Linux run or saved Linux samples")
    if (args.overlapped or args.process_exit) and (args.shell or (not args.read and os.name != "nt")):
        parser.error("this comparison needs a Windows run or saved Windows samples")
    if args.runs < 1:
        parser.error("--runs must be positive")
    if args.save and (args.shell or args.read):
        parser.error("--save requires --build or --prebuilt")
    if args.save and args.save.exists():
        parser.error("--save requires a new file")
    if args.shell:
        print("#!/bin/sh\nset -eu\ncd /gate")
        for n, strategy, mode in cases(args.runs, pidfd=args.pidfd):
            print("timeout 45 ./flow-O2-no-gc /gate/child-O0-gc", n, strategy, mode)
        return
    if args.read:
        log = args.read.read_text(errors="replace").splitlines()
        exits = [s for s in log if s.startswith("TN_VM_EXIT=")]
        if exits and exits != ["TN_VM_EXIT=0"]:
            raise ValueError("guest failed")
        lines = dropwhile(lambda line: not line.startswith("flow "), log)
    else:
        parent, child = args.prebuilt or build(args.build.resolve(), args.tn)
    samples = defaultdict(list)
    records = []
    for case in cases(args.runs, args.overlapped, args.process_exit, args.pidfd):
        if not args.read:
            raw = subprocess.check_output([parent.resolve(), child.resolve(), *map(str, case)],
                                          timeout=45, text=True)
            if args.save:
                records.append(raw)
            lines = iter(raw.splitlines())
        try:
            samples[case].append(read_sample(lines, case))
        except (StopIteration, ValueError) as exc:
            raise ValueError(f"Invalid or incomplete run at {case}") from exc
        if not args.read and list(lines):
            raise ValueError("unexpected extra output")
    if args.read and any(line.startswith("flow ") for line in lines):
        raise ValueError("unexpected extra runs")
    if args.save:
        with args.save.open("x", encoding="utf8") as output:
            output.writelines(records)
    report(samples)


if __name__ == "__main__":
    main()
