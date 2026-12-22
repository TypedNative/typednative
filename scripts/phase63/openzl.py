"""Opt-in OpenZL experiment. Build a pinned provider and run one TN fixture per profile."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import os
from pathlib import Path
import subprocess as sp
import sys
import tarfile
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
from linux_matrix import MODES

PINS = {
    "openzl": "3c94c29d813ddef3eafda15c36c4f41432b7f19839aeb3a9683b39607287b5ef",
    "zstd": "37d7284556b20954e56e1ca85b80226768902e2edabd3b649e9e72c0c9012ee3",
    "lz4": "537512904744b35e232912055ccf8ec66d768639ff3abe5788d90d792ec5f48b",
}


def prepare(tars, work):
    for name, pin in PINS.items():
        with (tars / (name + ".tar.gz")).open("rb") as source:
            if hashlib.file_digest(source, "sha256").hexdigest() != pin:
                sys.exit(f"unexpected {name} sources")
            source.seek(0)
            with tarfile.open(fileobj=source) as archive:
                for entry in archive:
                    path = entry.name.partition("/")[2]
                    if not entry.isfile():
                        continue
                    if name == "openzl":
                        if not path.startswith(("include/", "src/")) or not path.endswith((".c", ".h")):
                            continue
                    elif not path.startswith("lib/") or not path.endswith(".h"):
                        continue
                    entry.name = name + "/" + path
                    archive.extract(entry, work, filter="data")
    (work / "openzl/include/openzl/zl_config.h").write_text(
        "#define ZL_ALLOW_INTROSPECTION 0\n#define ZL_HAVE_X86_64_ASM 0\n"
        "#define OPENZL_HAVE_X86_64_ASM 0\n", encoding="ascii")


def run(args, work):
    linux = args.linux
    cc = ([os.environ["TN_VM_ZIG"], "cc", "-target", "x86_64-linux-gnu.2.39", "-g0"]
          if linux else ["clang"])
    includes = ["-Iopenzl/include", "-Iopenzl/src", "-Iopenzl/src/openzl/fse",
                "-Izstd/lib", "-Ilz4/lib"]
    sources = sorted((work / "openzl/src").rglob("*.c"))
    sources += [ROOT / "third_party" / name / (name + ".inc") for name in ("lz4", "zstd")]

    def compile_provider(pair):
        index, source = pair
        obj = work / f"provider{index}.o"
        flags = ["-mevex512"] if linux and source.name.endswith("pivco_avx512.c") else []
        sp.run([*cc, *flags, "-std=gnu11", "-x", "c", "-O1", "-DNDEBUG",
                "-D_CRT_SECURE_NO_WARNINGS", *includes, "-c", source, "-o", obj],
               cwd=work, check=True)
        return obj

    with ThreadPoolExecutor(args.jobs) as pool:
        objects = list(pool.map(compile_provider, enumerate(sources)))
    (work / "objects.rsp").write_text(
        "\n".join(f'"{p.as_posix()}"' for p in objects), encoding="utf-8")
    with (work / "runtime.c").open("wb") as out:
        sp.run([args.runtime.resolve()], stdout=out, check=True)
    lines = ["#!/bin/sh", "set -eu"]
    for mode in MODES:
        opt, gc = mode.split("-", 1)
        exe = args.out.resolve() / ("openzl-" + mode + ("" if linux else ".exe"))
        cross = ["--target-triple=x86_64-unknown-linux-gnu"] if linux else []
        with (work / "main.ll").open("wb") as ir:
            sp.run([args.tn.resolve(), "check", "--backend", "llvm", "--emit-llvm",
                    *cross, "-" + opt, *(["--no-gc"] if gc == "no-gc" else []),
                    HERE / "openzl.tn"], check=True, stdout=ir, cwd=work)
        sp.run(["clang", *(["--target=x86_64-unknown-linux-gnu"] if linux else []),
                "-" + opt, "-c", "main.ll", "-o", "main.o"], cwd=work, check=True)
        libs = ["-lpthread", "-ldl", "-lm"] if linux else ["-lws2_32", "-ladvapi32", "-lbcrypt"]
        sp.run([*cc, "-std=gnu11", "-" + opt, "-ffp-contract=off", *includes,
                *(["-DTN_NO_GC=1"] if gc == "no-gc" else []), "-D_CRT_SECURE_NO_WARNINGS",
                "runtime.c", HERE / "openzl.c", "main.o", "@objects.rsp", *libs, "-o", exe],
               cwd=work, check=True)
        if linux:
            lines.extend([f"./{exe.name} > actual.txt", 'test "$(cat actual.txt)" = ok',
                          f"echo passed {mode}"])
        elif sp.check_output([exe], cwd=work, timeout=90).strip() != b"ok":
            sys.exit(f"unexpected result for {mode}")
        print("built" if linux else "passed", mode, flush=True)
    if linux:
        (args.out / "run.sh").write_bytes(("\n".join(lines) + "\n").encode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("tn", "runtime", "tars", "out"):
        parser.add_argument("--" + arg, type=Path, required=True)
    parser.add_argument("--linux", action="store_true")
    parser.add_argument("--jobs", type=int, default=4)
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=args.out.resolve()) as tmp:
        prepare(args.tars, Path(tmp))
        run(args, Path(tmp))
