"""Compare prebuilt bench_log binaries, optionally adding bench_log_lazy.

Build all programs at the same optimization level and in the same GC mode.
The baseline only needs the original std.log API. No compilation or disk
output occurs in this runner.
"""
import argparse
from pathlib import Path
from statistics import median
import subprocess

MODES = (
    "filtered debug", "filtered eager fields", "manual guard", "text",
    "JSON reused fields", "JSON fresh fields", "JSON timestamp",
)
LAZY = ("eager context", "lazy inline", "lazy reused", "emit reused", "emit protected", "lazy enabled")


def measure(exe, modes):
    output = subprocess.run([str(exe.resolve())], text=True, stdout=subprocess.PIPE,
                            check=True, timeout=120).stdout
    rows = [tuple(map(int, line.split())) for line in output.splitlines()]
    if [row[0] for row in rows] != list(range(len(modes))) * 10:
        raise ValueError(f"{exe}: unexpected mode sequence")
    # First round warms all modes. Report per-call observations separately.
    for mode, n, ns, allocations, size in rows[len(modes):]:
        if n <= 0 or (size == 0) != (mode < 3):
            raise ValueError(f"{exe}: invalid event count or output size")
        yield modes[mode], (ns / n, allocations / n, size / n)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    target = parser.add_mutually_exclusive_group()
    target.add_argument("--lazy", type=Path)
    target.add_argument("--context", action="store_true",
                        help="compare two builds of bench_log_lazy.tn")
    args = parser.parse_args()
    samples = {}
    selected = LAZY if args.context else MODES
    pair = [("before", args.before, selected), ("after", args.after, selected)]
    for run in range(3):
        order = pair.copy()
        if run % 2:
            order.reverse()
        if args.lazy:
            order.append(("lazy", args.lazy, LAZY))
        for tag, exe, modes in order:
            for mode, sample in measure(exe, modes):
                samples.setdefault((tag, mode), []).append(sample)
    for mode in selected:
        # Timestamp precision may change between calls. All other outputs
        # must keep the same byte count per call across versions.
        if mode != "JSON timestamp":
            sizes = {row[2] for tag in ("before", "after") for row in samples[tag, mode]}
            if len(sizes) != 1:
                raise ValueError(f"{mode}: output size changed")
    print("version  case                   ns/call  alloc/call  bytes/call")
    for (tag, mode), values in samples.items():
        ns, allocs, size = map(median, zip(*values))
        print(f"{tag:8} {mode:21} {ns:9.2f} {allocs:11.3f} {size:11.2f}")


if __name__ == "__main__":
    main()
