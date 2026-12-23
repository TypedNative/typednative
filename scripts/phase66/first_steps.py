"""Exercise the SDK-first tutorial in a fresh workspace with a trusted tn binary."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def run(tn):
    tutorial = (ROOT / "manual/tutorials/getting-started.md").read_text(encoding="utf8")
    hello, test = re.findall(r"```tn\n(.*?)```", tutorial, re.S)
    generated, edited = re.findall(r"```text\n(.*?)```", tutorial, re.S)
    with tempfile.TemporaryDirectory(prefix="tn first project ") as tmp:
        work = Path(tmp)
        env = dict(os.environ, TN_DAEMON="0", TN_RUNTIME_CACHE_DIR=str(work / "runtime"))

        def execute(*args, expected=None):
            result = subprocess.run(args, cwd=work, env=env, text=True, capture_output=True,
                                    encoding="utf8", errors="replace", timeout=180)
            if result.returncode or (expected is not None and result.stdout != expected):
                raise RuntimeError(f"{args}: {result.returncode}\n{result.stdout}\n{result.stderr}")
            return result.stdout

        print(execute(tn, "--version").strip(), flush=True)
        (work / "hello.tn").write_text(hello, encoding="utf8")
        execute(tn, "run", "hello.tn", expected=edited)
        execute(tn, "init", "hello")
        work = work / "hello"
        execute(tn, "check", "src/main.tn")
        execute(tn, "run", "src/main.tn", expected=generated)
        (work / "src/main.tn").write_text(hello, encoding="utf8")
        execute(tn, "run", "src/main.tn", expected=edited)
        execute(tn, "build", "-O2", "--no-gc", "src/main.tn", "-o", "hello.exe")
        execute(work / "hello.exe", expected=edited)
        (work / "tests.tn").write_text(test, encoding="utf8")
        output = execute(tn, "test", "tests.tn")
        if "1 passed, 0 failed" not in output:
            raise RuntimeError(output)
        print("First project passed", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tn", required=True, type=Path)
    run(parser.parse_args().tn.resolve(strict=True))
