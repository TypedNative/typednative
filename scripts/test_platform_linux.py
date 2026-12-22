"""Build the I4 Linux cases using the Rust ownership suite's oracles."""
import os
from pathlib import Path
import shlex
import subprocess
import sys

from linux_matrix import ROOT, build_matrix, options
from test_math_linux import use_zig


def configure(parser):
    parser.set_defaults(tn=ROOT / "target/release/tn")
    parser.add_argument("--zig", type=Path)


def main():
    args = options(__doc__, configure=configure)
    src = args.out / "cases"
    subprocess.run([sys.executable, "-B", "scripts/cargo_checkout.py", "test", "--locked",
                    "--release", "-p", "driver", "--test", "stdlib_ownership", "--",
                    "export_platform_linux", "--exact", "--ignored"], cwd=ROOT,
                   env=dict(os.environ, TN_PLATFORM_OUT=str(src)), check=True)
    if args.zig:
        use_zig(args)
    cases = sorted(src.glob("*.tn"))
    if len(cases) != 21:
        raise ValueError("Incomplete ownership or I/O matrix")
    checks = []
    for case in cases:
        expected = case.with_suffix(".expected").read_text(encoding="utf-8")
        kind = case.with_suffix(".kind").read_text()
        if kind not in ("counts", "text") or not expected:
            raise ValueError(case)
        checks.append(f"    run {case.stem} {kind} {shlex.quote(expected)}")
    runner = ROOT / "scripts/map_linux/platform.sh"
    build_matrix(args, cases, runner)
    template = runner.read_text()
    if template.count("@CASES@") != 1:
        raise ValueError("Expected a single case list")
    (args.out / "run.sh").write_bytes(template.replace("@CASES@", "\n".join(checks)).encode())


if __name__ == "__main__":
    main()
