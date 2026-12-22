#!/usr/bin/env python3
"""Build the Linux Channel, ConcurrentMap and Array ownership matrix."""

import shlex

from linux_matrix import DRIVER, ROOT, build_matrix, options


def main():
    def configure(parser):
        parser.add_argument("--min-workers", type=int, choices=(2, 3, 4), default=4,
                            help="minimum concurrent map participants (default 4)")

    args = options(__doc__, configure=configure)
    # Pin the actual participants as well as the advertised runtime capacity.
    # Keep the host fixture portable to machines with fewer workers.
    case = DRIVER / "concurrent_map_contention.tn"
    text = case.read_text(encoding="utf-8")
    guard = "tn_parallel_last_participants() != tn_parallel_capacity()"
    if text.count(guard) != 1:
        raise RuntimeError("Missing contention participant assertion")
    source = args.out / case.name
    check = f"{guard} || tn_parallel_capacity() < {args.min_workers}"
    source.write_bytes(text.replace(guard, check).encode())
    tests = ROOT / "tests"
    layers = tests / "layers"
    fixtures = [layers / f"collections_{name}.tn" for name in ("deque", "growth", "index_stress")]
    faults = DRIVER / "channel_wait_failures.tn"
    sources = [
        faults,
        *fixtures, layers / "core_collections_map.tn", layers / "core_collections_set.tn",
        DRIVER / "channel_async.tn",
        DRIVER / "channel_dynamic.tn",
        DRIVER / "channel_ownership.tn",
        DRIVER / "channel_recovery.tn",
        DRIVER / "channel_wait.tn",
        tests / "layers/sync_channel_close.tn",
        tests / "layers/sync_channel_barrier_semaphore.tn",
        tests / "nested_optional/channel_try_receive.tn",
        DRIVER / "concurrent_map.tn",
        DRIVER / "concurrent_map_compound.tn",
        DRIVER / "concurrent_map_effects.tn",
        DRIVER / "concurrent_map_inspect.tn",
        DRIVER / "concurrent_map_owned.tn",
        source,
        DRIVER / "array_operations.tn",
        DRIVER / "array_comparator.tn",
        DRIVER / "array_ownership.tn",
    ]
    build_matrix(args, sources, ROOT / "scripts/map_linux/run.sh", fault_sources=(faults,))
    # Embed the exact oracles so the diskless runner only needs run.sh and ELF files.
    calls = []
    for src in fixtures:
        expected = src.with_suffix(".expected").read_text(encoding="utf-8").rstrip("\n")
        calls.append(f"run {src.stem} {shlex.quote(expected)}")
    runner = args.out / "run.sh"
    script = runner.read_bytes().replace(b"# LAYER_CASES", "\n        ".join(calls).encode())
    runner.write_bytes(script)


if __name__ == "__main__":
    main()
