"""Exercise a disposable offline installation with the native compiler."""
import argparse
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from install import CARES, TLS, TN, install, verify


def run(tn, base):
    with tempfile.TemporaryDirectory(prefix="tn64-", dir=base) as tmp:
        work = Path(tmp).resolve()
        prefix = work / "prefix"
        tls = Path(__file__).resolve().parents[2] / "third_party/tls"
        record = install(tn, tls, prefix)
        print("manifest", hashlib.sha256(record).hexdigest(), flush=True)
        install(tn, tls, prefix)
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("TN_")}
        env.update(TN_RUNTIME_CACHE_DIR=str(work / "rt"), TEMP=tmp, TMP=tmp, TMPDIR=tmp)
        source = work / "distribution.tn"
        shutil.copyfile(Path(__file__).with_suffix(".tn"), source)
        for opt in ("-O0", "-O2"):
            for gc in ("gc", "no-gc"):
                mode = opt[1:] + "-" + gc
                exe = work / (mode + (".exe" if os.name == "nt" else ""))
                flags = ["--no-gc"] if gc == "no-gc" else []
                cmd = [prefix / TN, "build", "--backend", "llvm", opt, *flags, source, "-o", exe]
                print("building", mode, flush=True)
                for attempt in range(2):
                    subprocess.run(cmd, cwd=work, env=env, check=True)
                    if subprocess.check_output([exe], cwd=work, env=env) != b"ok":
                        raise RuntimeError(f"probe failed: {mode}")
                    if attempt:
                        break
                    for name in (CARES, TLS):
                        path = prefix / name
                        hidden = path.rename(path.with_suffix(".off"))
                        try:
                            failed = subprocess.run(cmd, cwd=work, env=env, capture_output=True)
                            error = failed.stderr.decode(errors="replace")
                            if not failed.returncode or "E0702" not in error or f"installed {path.name} provider" not in error:
                                raise RuntimeError(f"missing {name} not diagnosed: {error}")
                        finally:
                            hidden.rename(path)
                print("passed", mode, flush=True)
        verify(prefix, record)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tn", required=True, type=Path)
    parser.add_argument("--base", type=Path, help="existing parent outside the checkout")
    args = parser.parse_args()
    run(args.tn.resolve(strict=True), args.base)
