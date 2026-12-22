"""Summarize the per-task output of bench_collection_tail.tn across runs."""

import argparse
from pathlib import Path
import re
from statistics import median


CASE = re.compile(r"channel (\d+) capacity (\d+) (send|receive)")
SAMPLE = re.compile(
    r"worker (\d+) (send|receive) (\d+) samples ns p50=(\d+) p95=(\d+) p99=(\d+) max=(\d+)"
)
EXPECTED = {(cap, n, op) for cap in (1, 64) for n in (1, 4, 32) for op in ("send", "receive")}


def read_run(path):
    results = {}
    key = None
    for line in path.read_text(encoding="utf-8").splitlines():
        case = CASE.fullmatch(line)
        if case and key is None:
            n, cap, op = case.groups()
            n = int(n)
            key = int(cap), n, op
            if key in results or key not in EXPECTED:
                raise ValueError(f"{path}: unexpected case {line}")
            workers = {}
        elif key is not None:
            if line.startswith("4000 transfers ns="):
                if workers.keys() != set(range(n + 1)):
                    raise ValueError(f"{path}: missing participant in {key}")
                # The last task is the single peer opposite the measured side.
                del workers[n]
                rows = list(workers.values())
                results[key] = (
                    *(median(col) for col in zip(*(row[:3] for row in rows))),
                    max(row[2] for row in rows),
                    max(row[3] for row in rows),
                )
                key = None
                continue
            match = SAMPLE.fullmatch(line)
            if not match:
                raise ValueError(f"{path}: invalid sample {line}")
            index, side, count, *times = match.groups()
            index = int(index)
            times = tuple(map(int, times))
            if (index in workers or index > n or (index < n) != (side == op)
                    or int(count) != (4000 // n if index < n else 4000)
                    or times != tuple(sorted(times))):
                raise ValueError(f"{path}: inconsistent sample {line}")
            workers[index] = times
    if key is not None or results.keys() != EXPECTED:
        raise ValueError(f"{path}: incomplete benchmark")
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", nargs="+", type=Path, help="one UTF-8 output per run")
    runs = [read_run(path) for path in parser.parse_args().runs]
    print("capacity participants side p50_us p95_us p99_us worst_p99_us max_us")
    for key in sorted(EXPECTED):
        columns = zip(*(run[key] for run in runs))
        print(*key, *(f"{median(col) / 1000:.2f}" for col in columns))


if __name__ == "__main__":
    main()
