"""Run provider boundary tests and replace only the native fragment for exact drop counts."""
import argparse
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from provider import ROOT, pin
sys.path.insert(0, str(ROOT / "scripts"))
from linux_matrix import MODES
from qemu_linux import DEFAULT_HOME

TEST = ROOT / "crates/runtime-c/tests"


def run(*args, **kw):
    subprocess.run(args, timeout=kw.pop("timeout", 300), check=True, **kw)


def execute(exe, work, expect_ok):
    # Only retry CreateProcess. Never replay a test that started or timed out.
    deadline = time.monotonic() + 30
    while True:
        try:
            child = subprocess.Popen([exe], cwd=work, stdout=subprocess.PIPE if expect_ok else None)
            break
        except OSError as error:
            if getattr(error, "winerror", None) not in (5, 32) or time.monotonic() >= deadline:
                raise
            time.sleep(0.5)
    with child:
        try:
            data, _ = child.communicate(timeout=120)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()
            raise
        if child.returncode or (expect_ok and data.rstrip(b"\r\n") != b"ok"):
            raise RuntimeError(f"{exe.name}: exit {child.returncode}, output {data!r}")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--tn", type=Path, required=True)
    p.add_argument("--runtime", type=Path, required=True, help="phase63_runtime example executable")
    p.add_argument("--bundles", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    p.add_argument("--linux", action="store_true", help="cross build for Ubuntu and run under QEMU")
    p.add_argument("--mode", choices=MODES, help="single native profile for diagnosis")
    profiles = p.add_mutually_exclusive_group()
    profiles.add_argument("--release", action="store_true",
                          help="match standalone C tests to the public provider and hold the IR bridge provider at O2")
    profiles.add_argument("--provider-o2", action="store_true",
                   help="use a fixed O2 provider across all program modes (I9)")
    p.add_argument("--build-only", action="store_true", help="defer VM execution")
    p.add_argument("--i10", action="store_true", help="include inline owners and I7 regressions")
    p.add_argument("--i7", action="store_true", help="run I7 and the I6 regressions")
    p.add_argument("--i6", action="store_true", help="also run the extended crypto fixtures")
    args = p.parse_args()
    if args.mode and args.linux:
        p.error("QEMU bundles require all profiles")
    if args.i10:
        args.i7 = True
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    tn = args.tn.resolve()
    linux = args.linux or sys.platform == "linux"
    cc = ["clang", "-D_CRT_SECURE_NO_WARNINGS"]
    if args.linux:
        cc = [os.environ["TN_VM_ZIG"], "cc", "-target", "x86_64-linux-gnu.2.39", "-g0"]
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        work = Path(tmp)
        with (work / "runtime.c").open("wb") as f:
            run(args.runtime.resolve(), stdout=f)
        lines = ["#!/bin/sh", "set -eu"]
        failures = []
        for mode in ([args.mode] if args.mode else MODES):
            opt, gc = mode.split("-", 1)
            flags = ["-DTN_NO_GC=1"] if gc == "no-gc" else []
            target = "linux" if linux else "windows"

            def toolchain(level):
                bundle = args.bundles.resolve() / (target + level)
                if pin(bundle) != bundle.with_suffix(".pin").read_text().strip():
                    raise ValueError(bundle)
                compiler = [*cc, "-std=gnu11", "-"+opt, *flags, "-I", bundle / "include"]
                libraries = ([bundle / "libcrypto.a", "-lpthread", "-ldl", "-lm"] if linux else
                             [bundle / "libcrypto.lib", "-lws2_32", "-lcrypt32", "-ladvapi32",
                              "-luser32", "-lbcrypt"])
                return compiler, libraries

            native, libs = toolchain("2" if args.provider_o2 or args.release else opt[1])
            standalone = toolchain(opt[1]) if args.release and opt == "O0" else (native, libs)
            run(*native, "-ffp-contract=off", "-c", "runtime.c", "-o", "runtime.o", cwd=work)
            cases = [("limits", "archive_limits.c"), ("vectors", "crypto.c"),
                     ("archive", "archive_lifetime.c"), ("crypto", "crypto.c")]
            run(*native, "-x", "c", "-c", ROOT / "third_party/sodium/sodium.inc",
                "-o", "sodium.o", cwd=work)
            if args.i6 or args.i7:
                run(*native, "-c", TEST / "crypto_module.c", "-o", "crypto_module.o", cwd=work)
                cases.extend((case, "crypto_module.o")
                             for case in ("hash", "kdf", "password", "aead", "keys"))
            if args.i7:
                cases.extend((case, "crypto_module.o") for case in ("blake3", "pq", "stream"))
            if args.i10:
                cases.extend([("inline", "crypto_module.o"),
                              ("wipe", Path(__file__).with_name("inline_lifetime.c").resolve())])
            for label, source in cases:
                name = f"{label}-{mode}"
                exe = out / (name if linux else name+".exe")
                extra = []
                # The standalone programs contain no TypedNative IR. Exercise the same
                # provider as the corresponding public mode, including portable O0.
                compiler, libraries = standalone
                if label not in ("limits", "vectors", "wipe"):
                    compiler, libraries = native, libs
                    fixture = ROOT / f"crates/driver/tests/phase63_{label}.tn"
                    if label == "inline":
                        fixture = Path(__file__).with_name("inline.tn").resolve()
                    cross = ["--target-triple=x86_64-unknown-linux-gnu"] if args.linux else []
                    with (work / "program.ll").open("wb") as f:
                        run(tn, "check", "--backend", "llvm", "--emit-llvm", *cross,
                            "-"+opt, *(["--no-gc"] if flags else []), fixture, stdout=f, cwd=work)
                    run("clang", *[arg.replace("--target-triple=", "--target=") for arg in cross],
                        "-"+opt, "-c", "program.ll", "-o", "program.o", cwd=work)
                    extra = ["-DTN_CRYPTO_LIFETIME", "program.o", "runtime.o"]
                    if label == "inline":
                        extra.append(fixture.with_suffix(".c"))
                if label not in ("archive", "limits", "wipe"):
                    extra.append("sodium.o")
                module = source == "crypto_module.o"
                run(*compiler, source if module else TEST / source, *extra, *libraries, "-o", exe, cwd=work)
                expect_ok = module or label == "wipe"
                if args.linux:
                    if expect_ok:
                        lines.extend([f"echo running {name}", f"./{name} > actual.txt",
                                      'test "$(cat actual.txt)" = ok'])
                    else:
                        lines.append("./" + name)
                else:
                    try:
                        execute(exe, work, expect_ok)
                    except (OSError, subprocess.TimeoutExpired, RuntimeError) as error:
                        print(f"failed {name}: {error}", flush=True)
                        failures.append(name)
                        continue
                print("built" if args.linux else "passed", name, flush=True)
            lines.extend(["echo", "echo passed " + mode])
        if failures:
            raise SystemExit(f"failed native tests: {failures}")
    if args.linux:
        (out / "run.sh").write_bytes(("\n".join(lines) + "\n").encode())
        if args.build_only:
            return
        run(sys.executable, "-B", ROOT / "scripts/qemu_linux.py", out,
            "--home", os.environ.get("TN_VM_HOME", DEFAULT_HOME), "--opt", "both", timeout=960)


if __name__ == "__main__":
    main()
