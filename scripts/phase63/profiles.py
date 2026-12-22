"""Exercise the compiler's profile selection against two pinned native providers."""
import argparse
import os
from pathlib import Path
import subprocess
import sys

from provider import ROOT, pin


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("tn", "out", "portable", "asm"):
        parser.add_argument("--" + option, type=Path, required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, TN_RUNTIME_CACHE_DIR=str(out / "cache"))
    system = "windows" if sys.platform == "win32" else "linux"
    exe = out / ("crypto.exe" if system == "windows" else "crypto")
    cmd = [args.tn.resolve(), "build", "--backend", "llvm", "-O2", "--no-gc",
           ROOT / "crates/driver/tests/phase63_crypto.tn", "-o", exe]

    def check(profile, error=None):
        env["TN_TLS_PROFILE"] = profile
        result = subprocess.run(cmd, env=env, text=True, capture_output=True, cwd=out, timeout=180)
        if error:
            if result.returncode == 0 or error not in result.stderr:
                raise RuntimeError(f"expected {error}, got {result.stderr}")
        else:
            if result.returncode:
                raise RuntimeError(result.stderr)
            subprocess.run([exe], cwd=out, check=True, timeout=30)
        print(f"passed {profile} ({error or 'run'})", flush=True)

    for name, other in (("portable", "asm"), ("asm", "portable")):
        bundle = getattr(args, name).resolve() / (system + "2")
        digest = bundle.with_suffix(".pin").read_text().strip()
        if pin(bundle) != digest:
            raise ValueError(bundle)
        env.update(TN_TLS_PREBUILT_DIR=str(bundle), TN_TLS_PREBUILT_SHA256=digest)
        check("auto")
        check(name)
        check(other, "does not match TN_TLS_PROFILE")
        check("invalid", "TN_TLS_PROFILE must be")
        env["TN_TLS_PREBUILT_SHA256"] = "0" * 64
        check("auto", "SHA256 mismatch")


if __name__ == "__main__":
    main()
