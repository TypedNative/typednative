"""Build opt-in LZAV TN profiles and an O2 raw-block benchmark. Never starts a VM.

Run after https-env.ps1 and build-env.ps1. Use --fetch once, or supply the
unmodified pinned header offline with --header. Use a fresh --out per target.
"""
import argparse
import hashlib
import os
from pathlib import Path
import statistics
import subprocess as sp
import sys
import tempfile
import urllib.request

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from linux_matrix import MODES

# LZAV 7.2, MIT. The complete upstream notice stays in the verified header.
REV = "5a60cfd78e6f6dd8347a905d520b8d03ff5ea2f4"
URL = f"https://raw.githubusercontent.com/avaneev/lzav/{REV}/lzav.h"
SHA256 = "b196f6a58919c4c6246f33cd570c878dd6f43aa36039da32ed94fec53850bb53"


def provider(args):
    if args.fetch:
        with urllib.request.urlopen(URL, timeout=45) as response:
            data = response.read(256 * 1024)
    else:
        data = args.header.read_bytes()
    if hashlib.sha256(data).hexdigest() != SHA256:
        sys.exit("LZAV header checksum mismatch")
    if args.fetch:
        args.header.parent.mkdir(parents=True, exist_ok=True)
        with args.header.open("xb") as output:
            output.write(data)
    return data


def summarize(output):
    groups = {}
    for line in output.decode("ascii").splitlines():
        dataset, codec, sample, rounds, size, packed, enc, dec = line.split(",")
        mib = int(rounds) * int(size) / 1048576
        groups.setdefault((dataset, codec, int(packed)), []).append(
            (mib * 1e9 / int(enc), mib * 1e9 / int(dec)))
    if len(groups) != 4 or any(len(rows) != 5 for rows in groups.values()):
        raise ValueError("incomplete benchmark")
    print("dataset,codec,packed_bytes,encode_MiB_s,decode_MiB_s")
    for key, rows in groups.items():
        print(*key, *(f"{statistics.median(col):.2f}" for col in zip(*rows)), sep=",")


def build(args, work):
    out = args.out.resolve()
    linux = args.linux
    suffix = "" if linux else ".exe"
    cc = ([os.environ["TN_VM_ZIG"], "cc", "-target", "x86_64-linux-gnu.2.39", "-g0"]
          if linux else ["clang", "-D_CRT_SECURE_NO_WARNINGS"])
    cc += ["-std=gnu11", "-I."]
    libs = ["-lpthread", "-ldl", "-lm"] if linux else ["-lws2_32", "-ladvapi32", "-lbcrypt"]
    cross = ["--target-triple=x86_64-unknown-linux-gnu"] if linux else []

    def run(cmd, **kw):
        sp.run(cmd, cwd=work, check=True, **kw)

    with (work / "runtime.c").open("wb") as runtime:
        run([args.runtime.resolve()], stdout=runtime)
    lines = ["#!/bin/sh", "set -eu"]
    for mode in MODES:
        opt, gc = mode.split("-", 1)
        exe = out / ("lzav-" + mode + suffix)
        with (work / "program.ll").open("wb") as ir:
            run([args.tn.resolve(), "check", "--backend", "llvm", "--emit-llvm", *cross,
                 "-" + opt, *(["--no-gc"] if gc == "no-gc" else []),
                 HERE / "lzav_test.tn"], stdout=ir)
        run(["clang", *(["--target=x86_64-unknown-linux-gnu"] if linux else []),
             "-" + opt, "-c", "program.ll", "-o", "main.o"])
        run([*cc, "-" + opt, "-ffp-contract=off", *(["-DTN_NO_GC=1"] if gc == "no-gc" else []),
             "runtime.c", HERE / "lzav.c", "main.o", *libs, "-o", exe])
        if linux:
            lines.extend([f'if [ "$2" = both ] || [ "$2" = {opt} ]; then',
                          f"  ./{exe.name} > actual.txt", '  test "$(cat actual.txt)" = ok',
                          f"  echo passed {mode}", "fi"])
        elif sp.check_output([exe], cwd=work, timeout=90).strip() != b"ok":
            sys.exit(f"bad stdout: {mode}")
        print("built" if linux else "passed", mode, flush=True)

    # Match qemu_linux.bundle_files naming. This binary is native C, no GC.
    bench = out / ("bench_lzav-O2-no-gc" + suffix)
    run([*cc, "-O2", "-DNDEBUG", "-x", "c", "-c", ROOT / "third_party/lz4/lz4.inc",
         "-o", "lz4.o"])
    run([*cc, "-O2", "-DNDEBUG", HERE / "bench_lzav.c", HERE / "lzav.c",
         "lz4.o", *libs, "-o", bench])
    if linux:
        lines.append(f'if [ "$2" != O0 ]; then ./{bench.name}; fi')
        (out / "run.sh").write_bytes(("\n".join(lines) + "\n").encode())
    else:
        output = sp.check_output([bench], cwd=work, timeout=120)
        (out / "samples.csv").write_bytes(
            b"dataset,codec,sample,iterations,bytes,packed,encode_ns,decode_ns\n" + output)
        summarize(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("tn", "runtime", "header", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--fetch", action="store_true")
    parser.add_argument("--linux", action="store_true")
    args = parser.parse_args()
    header = provider(args)
    args.out.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=args.out.resolve()) as tmp:
        work = Path(tmp)
        (work / "lzav.h").write_bytes(header)
        build(args, work)
