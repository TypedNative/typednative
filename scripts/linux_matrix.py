"""Shared LLVM build matrix for self-contained Linux test bundles."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
DRIVER = ROOT / "crates/driver/tests"
MODES = ("O0-gc", "O0-no-gc", "O2-gc", "O2-no-gc")


def build_command(tn, target, mode):
    opt, gc = mode.split("-", 1)
    command = [tn, "build", "--backend", "llvm", "-" + opt]
    if target:
        command.append("--target-triple=" + target)
    if gc == "no-gc":
        command.append("--no-gc")
    return command


def build(tn, target, out, source, mode, *, os_faults=False):
    name = source.stem + "-" + mode
    dest = out / name
    command = build_command(tn, target, mode)
    env = dict(os.environ, TN_TEST_OS_FAULTS="1") if os_faults else None
    subprocess.run([*command, source, "-o", dest], cwd=out, env=env, check=True, timeout=300)
    with dest.open("rb") as binary:
        if binary.read(4) != b"\x7fELF":
            raise RuntimeError(f"{name} is not a Linux ELF")
    print("built", name, flush=True)


def options(description, *, configure=None):
    p = argparse.ArgumentParser(description=description)
    p.add_argument("--out", type=Path, required=True, help="new directory for the test bundle")
    p.add_argument("--tn", type=Path, default=os.environ.get("TN_TEST_TN", "target/debug/tn"))
    p.add_argument("--target-triple", help="for cross builds with a matching clang toolchain")
    p.add_argument("--jobs", type=int, default=2)
    if configure:
        configure(p)
    args = p.parse_args()
    if args.jobs < 1:
        p.error("--jobs must be positive")
    out = args.out.resolve()
    out.mkdir(parents=True)
    args.out = out
    return args


def build_matrix(args, sources, runner, *, no_gc_sources=None, fault_sources=()):
    # A collector-specific fixture can supply an owned implementation for
    # --no-gc. Keep the executable name and the output oracle identical.
    overrides = no_gc_sources or {}
    for original, owned in overrides.items():
        if original not in sources or original.stem != owned.stem:
            raise ValueError(f"Invalid no-GC fixture override: {original} -> {owned}")
    out = args.out
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        jobs = []
        for mode in MODES:
            for src in sources:
                source = overrides.get(src, src) if mode.endswith("-no-gc") else src
                jobs.append(pool.submit(build, args.tn.resolve(), args.target_triple, out,
                                        source, mode, os_faults=src in fault_sources))
        for job in jobs:
            job.result()
    (out / "run.sh").write_bytes(runner.read_bytes().replace(b"\r\n", b"\n"))
    print(f"Built {len(jobs)} TypedNative programs in {out}")
