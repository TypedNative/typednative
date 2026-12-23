"""Exercise the actual SDK CLI, changing drivers without cleaning between builds."""
import json
import shutil
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def check(tn, work):
    source = work / "sample.tn"
    source.write_text("function main(): void { println(42); }\n")
    cache = work / "runtime"
    exe = work / "program.exe"
    env = dict(os.environ, TN_DAEMON="0", TN_RUNTIME_CACHE_DIR=str(cache), TN_RUNTIME_CACHE="1")
    env.pop("TN_TOOLCHAIN", None)

    def invoke(*args, fail=False, **settings):
        p = subprocess.run([tn, *args], cwd=work, env=dict(env, **settings),
                           capture_output=True, text=True, timeout=450)
        if bool(p.returncode) != fail:
            raise RuntimeError((args, p.returncode, p.stdout, p.stderr))
        return p.stderr if fail else p.stdout.strip()

    assert "unknown toolchain" in invoke("build", source, "--toolchain=bad", fail=True)
    assert "TN_ZIG" in invoke("build", source, "--toolchain=zig", fail=True, TN_ZIG="missing")
    assert "does not support" in invoke("run", source, "--toolchain=zig",
                                        "--target-triple=x86_64-pc-windows-msvc", fail=True)
    drivers = ["clang", "zig"]
    if sys.platform == "win32":
        drivers.append("llvm-mingw")
        clang = shutil.which("clang")
        assert clang and "TN_LLVM_MINGW" in invoke(
            "build", source, "--toolchain=llvm-mingw", fail=True, TN_LLVM_MINGW=clang)
    else:
        assert "does not support" in invoke("build", source, "--toolchain=llvm-mingw", fail=True)
    for driver in drivers:
        info = json.loads(invoke("doctor", "--json", "--toolchain", driver, TN_TOOLCHAIN="bad"))
        assert info["ok"] and info["toolchain"] == driver, info
        print("doctor", driver, info["clang"], flush=True)

    modes = [("-O0",), ("-O2", "--no-gc")]
    if "--full" in sys.argv[2:]:
        modes.extend([("-O0", "--no-gc"), ("-O2",)])
    for flags in modes:
        known = set(cache.glob("*.o"))
        for driver in drivers:
            invoke("build", source, "-o", exe, "--toolchain=" + driver, *flags)
            assert subprocess.check_output([exe], cwd=work).strip() == b"42"
            current = set(cache.glob("*.o"))
            assert current > known, (driver, known, current)
            known = current
            assert invoke("run", source, *flags, TN_TOOLCHAIN=driver) == "42"
            assert set(cache.glob("*.o")) == known
            print("build/run", flags, driver, "passed", flush=True)
        invoke("build", source, "-o", exe, *flags)
        assert set(cache.glob("*.o")) == known
        assert subprocess.check_output([exe], cwd=work).strip() == b"42"
    print("cache isolation and reuse passed", flush=True)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check(Path(sys.argv[1]).resolve(strict=True), Path(tmp))
