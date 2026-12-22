"""LLVM I5/I8/I10 regression matrix, on the host or as an Ubuntu QEMU bundle."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from linux_matrix import ROOT, DRIVER, MODES, build_command, build_matrix, options


def main():
    def configure(p):
        p.add_argument("platform", choices=["windows", "linux"])

    args = options(__doc__, configure=configure)
    cases = [DRIVER / f"phase63_{name}.tn" for name in
             ("varint", "binary", "frames", "archive", "zip",
              "tar", "brotli", "fastlanes", "alp", "fsst", "queries", "ct")]
    runner = ROOT / "scripts/phase63/i5.sh"
    if args.platform == "linux":
        if os.name == "nt" and not args.target_triple:
            args.target_triple = "x86_64-unknown-linux-gnu"
        build_matrix(args, cases, runner)
        return
    if os.name != "nt" or args.target_triple:
        sys.exit("Windows execution needs a native compiler")
    for mode in MODES:
        for case in cases:
            exe = args.out / f"{case.stem}-{mode}.exe"
            print("building", exe.name, flush=True)
            subprocess.run([*build_command(args.tn.resolve(), None, mode), case, "-o", exe],
                           cwd=args.out, check=True, timeout=600)
            # Give each filesystem fixture an isolated root. A pending
            # Windows directory deletion must not collide with another mode.
            with tempfile.TemporaryDirectory(dir=args.out) as scratch:
                data = subprocess.check_output([exe.resolve()], cwd=scratch, timeout=90)
            if data.rstrip(b"\r\n") != b"ok":
                raise RuntimeError(f"{exe.name}: {data!r}")
        print("passed", mode, flush=True)


if __name__ == "__main__":
    main()
