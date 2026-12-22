#!/usr/bin/env python3
"""Run Cargo from this checkout, even from a shell initialized in another tree."""

import os
from pathlib import Path
import subprocess
import sys


def environment(root, inherited):
    root = root.resolve(strict=True)
    target = root / "target"
    env = inherited.copy()
    # Cargo's relative fingerprints can be identical in two different trees.
    # Keep both the intermediate build directory and final artifacts local.
    paths = {
        "CARGO_TARGET_DIR": target,
        "CARGO_BUILD_BUILD_DIR": target,
        "TN_TEST_SCRATCH": target / "test-scratch",
        "TN_RUNTIME_CACHE_DIR": target / "tn_incr-rt",
        "TEMP": target / "tmp",
        "TMP": target / "tmp",
        "TMPDIR": target / "tmp",
    }
    for path in set(paths.values()):
        if path.resolve() != path:
            raise ValueError(f"checkout artifact path redirects elsewhere: {path}")
        path.mkdir(parents=True, exist_ok=True)
    env.update({key: str(path) for key, path in paths.items()})
    # Driver tests default to Cargo's own CARGO_BIN_EXE_tn. An inherited
    # TN_TEST_TN would silently run a different compiler or profile.
    env.pop("TN_TEST_TN", None)
    env["TN_TLS_PROVIDER_DIR"] = str(root / "third_party" / "tls")
    return env


def main(args):
    root = Path(__file__).resolve().parents[1]
    return subprocess.call(["cargo", *args], cwd=root, env=environment(root, os.environ))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
