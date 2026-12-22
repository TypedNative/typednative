#!/usr/bin/env python3
"""Build a Linux test bundle for std.yaml, std.csv, std.rand, std.log, std.tracing and std.metrics."""

import subprocess

from linux_matrix import DRIVER, ROOT, build_matrix, options

RUNTIME = ROOT / "crates/runtime-c"
SUPPORT = ROOT / "scripts/data_linux"


def failure_case(out):
    # Mirror driver/tests/rand.rs without introducing a runtime test switch.
    source = (ROOT / "crates/resolve/src/std_rand.tn").read_text(encoding="utf-8")
    declaration = """@effect_ceiling("may_suspend,opaque_io")
extern(native) function tn_rand_fill(output: Ptr<u8>, len: usize): i32;"""
    if source.count(declaration) != 1:
        raise RuntimeError("Expected one std.rand provider declaration")
    program = source.replace(declaration, "").replace("tn_rand_fill(", "fake_fill(")
    program += (DRIVER / "rand_failure.tn").read_text(encoding="utf-8")
    path = out / "rand_failure.tn"
    path.write_bytes(program.encode())
    return path


def scanners(out, target):
    command = ["clang", "-std=c11", "-Wall", "-Wextra", "-Werror", "-I", RUNTIME / "src"]
    if target:
        command.append("--target=" + target)
    for opt in ("O0", "O2"):
        for name, flags in (("native", []), ("scalar", ["-DTN_CSV_SCALAR"])):
            dest = out / f"scan-{name}-{opt}"
            subprocess.run([*command, "-" + opt, *flags, RUNTIME / "tests/csv_boundaries.c",
                            "-o", dest], check=True, timeout=120)


def main():
    def configure(parser):
        suite = parser.add_mutually_exclusive_group()
        suite.add_argument("--log-full", action="store_true",
                           help="log regressions and ENOSPC on a disposable QEMU tmpfs")
        suite.add_argument("--log-csv", action="store_true",
                           help="only log, tracing, metrics and typed CSV, run with sh run.sh log-csv")

    args = options(__doc__, configure=configure)
    logs = [DRIVER / f"log_{name}.tn" for name in ("cases", "write_failure", "p0", "p1")]
    if args.log_full:
        build_matrix(args, [*logs, DRIVER / "log_disk_full.tn"], SUPPORT / "run.sh")
        return
    focused = [
        DRIVER / "csv_typed.tn", DRIVER / "optional_ctor_ownership.tn", *logs,
        DRIVER / "tracing.tn", DRIVER / "metrics.tn",
    ]
    if args.log_csv:
        build_matrix(args, focused, SUPPORT / "run.sh")
        return
    sources = [
        DRIVER / "yaml_cases.tn", DRIVER / "yaml_writer.tn",
        DRIVER / "csv_cases.tn", DRIVER / "csv_incremental.tn", DRIVER / "csv_options.tn",
        DRIVER / "rand_seeded.tn", DRIVER / "rand_system.tn", failure_case(args.out),
        *focused,
    ]
    scanners(args.out, args.target_triple)
    build_matrix(args, sources, SUPPORT / "run.sh")


if __name__ == "__main__":
    main()
