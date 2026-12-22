"""Exercise actual archived distributions in a private temporary workspace."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

from lifecycle import change, checked
from install import TN, PROGRAMS, EXAMPLES


def run(previous, candidate, base, manual, brotli=None):
    with tempfile.TemporaryDirectory(dir=base, prefix="tn-i5-") as tmp:
        work = Path(tmp).resolve()
        prefix = work / "TypedNative SDK"
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TN_")}
        env.update(TN_RUNTIME_CACHE_DIR=str(work / "rt"), TMP=tmp, TEMP=tmp, TMPDIR=tmp)
        def execute(*args):
            return subprocess.check_output(args, cwd=work, env=env, timeout=3600)

        new = candidate[2]
        if previous is not None:
            old = previous[2]
            if old == new:
                raise ValueError("expected distinct releases")
            if change(prefix, *previous[:2]) != old:
                raise ValueError("wrong baseline")
            print(execute(prefix / TN, "--version").decode().strip(), old, flush=True)
            try:
                change(prefix, candidate[0], "0" * 64, old)
            except ValueError as exc:
                if "archive digest" not in str(exc):
                    raise
            else:
                raise RuntimeError("accepted wrong checksum")
            checked(prefix, old)
            if change(prefix, *candidate[:2], old) != new:
                raise ValueError("wrong upgrade")
            checked(prefix, new)
            print("upgraded", new, flush=True)
        for install in (("upgrade", "clean") if previous is not None else ("clean",)):
            if install == "clean":
                if change(prefix, *candidate[:2]) != new:
                    raise RuntimeError("clean installation mismatch")
            for opt in ("-O0", "-O2"):
                for policy in ("gc", "no-gc"):
                    flags = ["--no-gc"] if policy == "no-gc" else []
                    stems = [*PROGRAMS, "hello", "archive_crypto"]
                    if brotli:
                        stems.append("phase63_brotli")
                    for stem in stems:
                        src = (prefix / EXAMPLES if stem in PROGRAMS else manual) / stem
                        if stem == "phase63_brotli":
                            src = brotli
                        exe = work / (stem + (".exe" if os.name == "nt" else ""))
                        exe.unlink(missing_ok=True)
                        print("building", install, opt, policy, stem, flush=True)
                        execute(prefix / TN, "build", "--backend", "llvm", opt, *flags,
                                src.with_suffix(".tn"), "-o", exe)
                        expected = "ok" if stem in ("archive_crypto", "phase63_brotli") else src.with_suffix(".expected").read_text()
                        if execute(exe).decode().replace("\r\n", "\n") != expected:
                            raise RuntimeError(f"unexpected output: {stem}")
                    print("passed", install, opt, policy, flush=True)
            change(prefix, current=new)
            if os.path.lexists(prefix):
                raise RuntimeError("prefix remains")
            print("removed", install, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--base", type=Path, required=True)
    p.add_argument("--brotli", type=Path)
    for name in ("previous", "candidate"):
        p.add_argument(name, nargs=3)
    args = p.parse_args()
    def package(values):
        return Path(values[0]).resolve(), *values[1:]
    run(package(args.previous), package(args.candidate), args.base, Path.cwd(), args.brotli)
