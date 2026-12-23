"""Windows x64 ABI and source-level debugger qualification. Requires all three drivers."""
import itertools
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent


def run(*args):
    result = subprocess.run(args, capture_output=True, text=True, errors="replace", timeout=240)
    if result.returncode or "libunwind:" in result.stderr + result.stdout:
        raise RuntimeError((args, result.returncode, result.stdout, result.stderr))
    return result.stdout


def exercise(tn, work, name, cc, cxx, debug, opt, no_gc):
    stem = f"{name}{opt}-{'owned' if no_gc else 'gc'}"
    exe = work / (stem + ".exe")
    obj = work / (stem + ".obj")
    dll = work / ("foreign-" + stem + ".dll")
    lib = dll.with_suffix(".lib")
    run(*cc, opt, "-c", HERE / "abi.c", "-o", obj)
    # The DLL owns its exception runtime. No C++ value crosses the C ABI.
    link = ["-fexceptions", "-fcxx-exceptions"] if name == "clang" else [
        f"-Wl,--out-implib,{lib}"]
    run(*cxx, opt, "-shared", HERE / "abi.cpp", *link, "-o", dll)
    run(tn, "build", HERE / "abi.tn", "--toolchain", name, opt, "-g",
        *(["--no-gc"] if no_gc else []), "--link", obj, "--link", lib, "-o", exe)
    expected = ["42", "43", "5000000042", "5", "-9"]
    if run(exe).splitlines() != expected or not exe.with_suffix(".pdb").is_file():
        raise RuntimeError(f"{stem}: wrong result or missing PDB")
    trace = run(debug, "--no-lldbinit", "-b", exe, "-o", "breakpoint set -f abi.tn -l 8",
                "-o", "run", "-o", "frame variable x", "-o", "bt", "-o", "continue")
    if not all(token in trace for token in ("stop reason = breakpoint", "abi.tn:", "x = 21",
                                             "exited with status = 0")):
        raise RuntimeError(trace)
    if opt == "-O0" and not re.search(r"frame #0:.*twice.*frame #1:.*visit.*frame #2:.*apply.*frame #3:.*main", trace, re.S):
        raise RuntimeError(trace)
    if opt == "-O2":
        # Unwind metadata is also required in stripped release builds.
        release = work / (stem + "-release.exe")
        run(tn, "build", HERE / "abi.tn", "--toolchain", name, opt,
            *(["--no-gc"] if no_gc else []), "--link", obj, "--link", lib, "-o", release)
        if run(release).splitlines() != expected:
            raise RuntimeError(f"{stem}: wrong release result")
    print(stem, "passed", flush=True)


def main():
    tn = Path(sys.argv[1]).resolve(strict=True)
    mingw = Path(os.environ["TN_LLVM_MINGW"])
    zig = os.environ["TN_ZIG"]
    lldb = os.environ.get("TN_LLDB_EXE", mingw.with_name("lldb.exe"))
    drivers = {
        "clang": (["clang"], ["clang++"]),
        "llvm-mingw": ([mingw], [mingw.with_name("x86_64-w64-mingw32-clang++.exe"), "-static"]),
        "zig": ([zig, "cc", "-target", "x86_64-windows-gnu"],
                [zig, "c++", "-target", "x86_64-windows-gnu"]),
    }
    os.environ["TN_DAEMON"] = "0"
    with tempfile.TemporaryDirectory() as tmp:
        for name, opt, no_gc in itertools.product(sys.argv[2:] or drivers, ("-O0", "-O2"), (False, True)):
            exercise(tn, Path(tmp), name, *drivers[name], lldb, opt, no_gc)


if __name__ == "__main__":
    main()
