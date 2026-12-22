"""Run every manual program with a reference output using the packaged compiler."""
import os
import re
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

from lifecycle import change
from install import TN


# These manual programs demonstrate managed values or a borrowed ABI slice.
GC_ONLY = {"calc_host": "E2005", "control": "E2004", "declarations": "E2004",
           "stdlib": "E2004", "structural": "E2004"}


def run(package, sha, manifest, sources, base):
    with tempfile.TemporaryDirectory(dir=base) as tmp:
        work = Path(tmp).resolve()
        prefix = work / "prefix"
        if change(prefix, package, sha) != manifest:
            raise RuntimeError("incorrect installation")
        with tarfile.open(sources) as tar:
            tar.extractall(work, filter="data")
        oracles = sorted(work.glob("**/*.expected"))
        oracles = [p for p in oracles if prefix not in p.parents]
        if len(oracles) != 16:
            raise RuntimeError(oracles)
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TN_")}
        env.update(TN_RUNTIME_CACHE_DIR=str(work / "rt"), TMP=tmp, TEMP=tmp, TMPDIR=tmp)

        def execute(*args):
            return subprocess.check_output(args, cwd=work, env=env, timeout=300)

        failures = []
        for opt in ("-O0", "-O2"):
            for policy in ("gc", "no-gc"):
                flags = ["--no-gc"] if policy == "no-gc" else []
                compiler = [prefix / TN, "build", "--backend", "llvm", opt, *flags]
                rejected = 0
                for oracle in oracles:
                    src = oracle.with_suffix(".tn")
                    print("manual", src.name, opt, policy, flush=True)
                    exe = work / ("example.exe" if os.name == "nt" else "example")
                    exe.unlink(missing_ok=True)
                    try:
                        if src.name == "calc_host.tn":
                            lib = "calc_lib.dll" if os.name == "nt" else "calc_lib.so"
                            if os.name != "nt":
                                src.write_text(src.read_text().replace("calc_lib.dll", "./calc_lib.so"))
                            execute(*compiler, "--shared", "calc_lib.tn", "-o", lib)
                        if flags and src.stem in GC_ONLY:
                            result = subprocess.run([*compiler, src, "-o", exe], cwd=work,
                                                    env=env, capture_output=True, timeout=300)
                            errors = result.stderr.decode(errors="replace")
                            codes = re.findall(r"error\[(E\d+)\]", errors)
                            if result.returncode != 1 or exe.exists() or codes != [GC_ONLY[src.stem]]:
                                raise ValueError(errors)
                            rejected += 1
                            continue
                        execute(*compiler, src, "-o", exe)
                        actual = execute(exe).decode().replace("\r\n", "\n")
                        if actual != oracle.read_text():
                            raise ValueError(actual)
                    except (subprocess.CalledProcessError, ValueError) as exc:
                        failures.append((src.name, opt, policy, str(exc)))
                if not failures:
                    if rejected != (len(GC_ONLY) if flags else 0):
                        raise RuntimeError("missing GC restriction")
                    print("executed", len(oracles) - rejected, "rejected", rejected)
                    print("passed manual", opt, policy, flush=True)
        change(prefix, current=manifest)
        if failures:
            raise RuntimeError(failures)


if __name__ == "__main__":
    run(Path("after.tar").resolve(), *sys.argv[1:], "manual.tar", "/tmp")
