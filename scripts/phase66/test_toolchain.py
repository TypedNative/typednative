"""Exercise a fresh offline installation without a system clang on PATH."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def size(tree):
    return sum(f.stat().st_size for f in tree.rglob("*") if f.is_file())


def exercise(offline, clang):
    script = Path(__file__).resolve().with_name("sdk.py")
    exe = ".exe" if os.name == "nt" else ""
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        prefix = root / "clean SDK"
        env = dict(os.environ, TN_DAEMON="0", TN_RUNTIME_CACHE_DIR=str(root / "runtime"))
        if exe:
            env["PATH"] = os.pathsep.join(d for d in env["PATH"].split(os.pathsep)
                                         if d and not (Path(d) / "clang.exe").exists())
        else:
            tools = root / "tools"
            tools.mkdir()
            for name in ("ld", "as", "sh", "ssh-keygen", "minisign"):
                if path := shutil.which(name):
                    (tools / name).symlink_to(path)
            env["PATH"] = str(tools)
        assert not shutil.which("clang", path=env["PATH"])

        def run(*args, status=0):
            result = subprocess.run(args, cwd=root, env=env, capture_output=True, text=True)
            if result.returncode != status:
                raise RuntimeError((args, result.stdout, result.stderr))
            return result.stdout

        setup = [sys.executable, "-I", "-B", script]
        location = ["--prefix", prefix]
        install = [*setup, "install", *location, "--offline", offline, "--version", "v0.0.1",
                   "--no-path", "--bundle-clang"]
        run(*install, root / "missing", status=2)
        assert not prefix.exists()
        print(run(*install, clang), flush=True)
        native = prefix / "manager/native"
        compiler = native / "bin" / ("clang" + exe)
        print("SDK bytes", size(prefix / "versions"), "driver", compiler.stat().st_size,
              "bin", size(native / "bin"), "headers", size(native / "lib"), "total prefix", size(prefix), flush=True)
        tn = prefix / "sdk/bin" / ("tn" + exe)
        info = json.loads(run(tn, "doctor", "--json"))
        assert info["ok"] and compiler.samefile(info["clang"]), info
        (root / "main.tn").write_text("function main(): void { println(42); }\n")
        out = root / ("example" + exe)
        run(tn, "build", "main.tn", "-o", out)
        assert run(out).strip() == "42"
        run(*install, clang, status=2)
        extra = native / "unexpected"
        extra.write_text("foreign")
        run(*setup, "uninstall", *location, status=2)
        extra.unlink()
        run(*setup, "uninstall", *location)
        assert not prefix.exists()
        print("Clean installation, native build and removal passed", flush=True)


if __name__ == "__main__":
    exercise(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
