"""Compare prebuilt, instrumented pipeline fixtures on the same host."""
import argparse
import math
from pathlib import Path
from statistics import median
import subprocess


def sample(binary, child, concurrency):
    output = subprocess.check_output(
        [binary, child, str(concurrency)], text=True, timeout=25
    ).splitlines()
    launch, interval, *ends = [line.split() for line in output]
    if launch[0] != "launch" or interval[0] != "sample":
        raise ValueError(output)
    count, launch_ns, job_bytes = map(int, launch[1:])
    elapsed, cpu, wakes, at = map(int, interval[1:])
    if (count != concurrency or len(ends) != count or elapsed < 500_000_000
            or any(tag != "done" or int(end) < at for tag, end in ends)):
        raise ValueError(f"incomplete run: {output}")
    return (100 * cpu / elapsed, wakes * 1e9 / elapsed, launch_ns / count / 1e6,
            job_bytes / count, [(int(end) - at) / 1e6 for _, end in ends])


def report(n, path, samples):
    cpu, wakes, spawn, record, batches = zip(*samples)
    times = sorted(t for batch in batches for t in batch)
    p95, p99 = (times[math.ceil(len(times) * q) - 1] for q in (.95, .99))
    print(f"{n:2} {path.name} cpu={median(cpu):.2f}% wakes/s={median(wakes):.1f} "
          f"launch={median(spawn):.3f}ms job={median(record):.0f}B "
          f"cancel n={len(times)} p95={p95:.3f}ms p99={p99:.3f}ms", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("child", type=Path)
    parser.add_argument("binaries", nargs="+", type=Path)
    parser.add_argument("--runs", type=int, default=5)
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    for n in (1, 8, 32):
        rows = {path.resolve(): [] for path in args.binaries}
        for i in range(args.runs):
            for path in (reversed(rows) if i % 2 else rows):
                rows[path].append(sample(path, args.child.resolve(), n))
        for path, samples in rows.items():
            report(n, path, samples)


if __name__ == "__main__":
    main()
