"""Run source-level packaging and first-use checks without a publication step."""
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]


def run(*args):
    print("+", *args, flush=True)
    subprocess.run([sys.executable, "-B", *args], cwd=ROOT, check=True)


def main():
    run("scripts/check_status.py", "--self-test")
    run("scripts/check_status.py")
    for test in ("phase65/test_sign", "phase66/test_sdk", "phase67/test_windows_audit",
                 "phase67/test_standalone", "phase67/test_bench_tls", "phase68/test_compression",
                 "phase70/test_rebuild", "phase70/test_lifecycle"):
        run(f"scripts/{test}.py")
    run("manual/tools/test_site.py")
    site = ROOT / "target/phase70/site"
    run("-m", "mkdocs", "build", "--strict", "--site-dir", site)
    run("manual/tools/build_verifier.py", site)
    run("scripts/phase69/test_verify.py", site)
    run("manual/tools/check_site.py", site)


if __name__ == "__main__":
    main()
