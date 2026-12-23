"""Build read-only test media for an already installed disposable Windows guest."""
import argparse
import hashlib
import io
import json
from pathlib import Path

import pycdlib

from provider_gate import program

HERE = Path(__file__).resolve().parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("archive", "manager", "iso"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    report = json.loads(args.archive.with_suffix(".json").read_bytes())
    image = pycdlib.PyCdlib()
    image.new(interchange_level=3)
    for path, name, field in [(args.archive, "SDK.TAR", "tar"), (args.manager, "TN_SDK.EXE", "manager")]:
        with path.open("rb") as f:
            if hashlib.file_digest(f, "sha256").hexdigest() != report[field]:
                raise ValueError(f"changed gate input: {path}")
        image.add_file(str(path), iso_path="/" + name + ";1")
    gate = program()
    image.add_fp(io.BytesIO(gate), len(gate), iso_path="/PROVIDE.TN;1")
    for path, name in [(HERE / "check_providers.ps1", "PROVIDE.PS1"),
                       (HERE / "test_profiles.ps1", "PROFILES.PS1"),
                       (HERE / "bench_profiles.tn", "BENCH.TN"),
                       (HERE / "runtime.tn", "RUNTIME.TN"), (Path(__file__).with_suffix(".cmd"), "GATE.CMD")]:
        data = path.read_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")
        image.add_fp(io.BytesIO(data), len(data), iso_path="/" + name + ";1")
    image.write(str(args.iso))
    image.close()


if __name__ == "__main__":
    main()
