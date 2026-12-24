"""Verify the complete v0.0.2 draft against the qualified inventory and local SSH tag."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

from rebuild import HERE, ROOT, digest

sys.path.insert(0, str(HERE.parent / "phase65"))
import sign

TAG = "v0.0.2"
REPORT = ROOT / "docs/status/phase-70-acc2c14.json"


def verify(directory):
    report = json.loads(REPORT.read_bytes())
    files = report["artifacts"]
    expected = set(files) | {name + ".minisig" for name in files} | {TAG + ".tag"}
    entries = list(directory.iterdir())
    if {p.name for p in entries} != expected or any(
        p.is_symlink() or not p.is_file() for p in entries
    ):
        raise ValueError("expected exactly the qualified files, signatures and offline tag")

    revision = report["revision"]
    for name, record in files.items():
        path = directory / name
        if path.stat().st_size != record["bytes"] or digest(path) != record["sha256"]:
            raise ValueError(f"unqualified file: {name}")

    tag = subprocess.check_output(["git", "cat-file", "tag", "refs/tags/" + TAG], cwd=ROOT)
    if (directory / (TAG + ".tag")).read_bytes() != tag:
        raise ValueError("offline tag differs from the local annotated tag")
    # The existing verifier checks the Git signature, tag target, signed checksum
    # digest, release metadata, both archives and all four companion signatures.
    subprocess.run([sys.executable, "-B", sign.__file__, "verify", directory, TAG,
                    "--revision", revision], cwd=ROOT, check=True)
    # The complete draft also signs the archives and the report individually.
    for name in sorted(files):
        if name.endswith(".tar.zst") or name == "verified.json":
            subprocess.run(["minisign", "-V", "-H", "-p", sign.HERE / "release.pub",
                            "-m", directory / name, "-x", directory / (name + ".minisig")],
                           check=True)
        comment = (directory / (name + ".minisig")).read_text(encoding="utf-8").splitlines()[2]
        if not comment.endswith(f"\tfile:{name}\thashed"):
            raise ValueError(f"wrong trusted filename: {name}")
    print(f"Verified {len(files)} Minisign signatures and the offline SSH tag for {revision}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory containing only the 17 release assets")
    verify(parser.parse_args().directory.resolve())
