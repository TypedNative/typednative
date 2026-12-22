#!/usr/bin/env python3
"""Build only the four native Linux ELFs for test_phase63.py --linux-crypto.

Run from the integrated checkout on a Linux x86-64 glibc build host with
the matching native compiler and offline provider. Use a new output path.

    python3 -B scripts/phase63/native_crypto.py --tn ./target/release/tn --out target/p63-elf

Transfer the four phase63_crypto-* files together to the Windows coordinator.
From the matching Windows checkout with the Linux cross toolchain configured:

    py -3 -B -X utf8 scripts/test_phase63.py linux --tn target/release/tn.exe --linux-crypto target/p63-elf --out target/p63-linux

The coordinator runs the resulting bundle with scripts/qemu_linux.py.
Neither build command executes the Linux fixtures.
"""

import argparse
import os
from pathlib import Path
import platform
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import linux_matrix


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tn", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if sys.platform != "linux" or platform.machine() != "x86_64":
        parser.error("The OpenSSL provider requires a native Linux x86-64 build host")
    print(os.confstr("CS_GNU_LIBC_VERSION"), flush=True)
    tn = args.tn.resolve(strict=True)
    source = (linux_matrix.DRIVER / "phase63_crypto.tn").resolve(strict=True)
    out = args.out.resolve()
    out.mkdir(parents=True)
    os.environ.update(TMPDIR=str(out), TMP=str(out), TEMP=str(out))
    for mode in linux_matrix.MODES:
        linux_matrix.build(tn, None, out, source, mode)
    print("Native crypto bundle ready for --linux-crypto", out)


if __name__ == "__main__":
    main()
