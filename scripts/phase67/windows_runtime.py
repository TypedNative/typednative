"""Record the Windows GNU runtime with the exact relocatable LLVM-MinGW bundle."""
import argparse
import os
from pathlib import Path
import shutil
import tempfile
import zipfile

from standalone import BASE, EXTRA, WIN_SHA, digest, selection
from sdk_runtime import record


def prepare(args, work):
    if digest(args.toolchain) != WIN_SHA:
        raise ValueError("unrecognized Windows toolchain")
    # Run the normal SDK discovery path. Never inherit a host LLVM or MSVC override.
    with zipfile.ZipFile(args.toolchain) as archive:
        for name in selection() + EXTRA + ["manifest.json"]:
            archive.extract(BASE + name, work)
    args.tn = Path(shutil.copyfile(args.tn, work / "tn.exe"))
    env = {k: v for k, v in os.environ.items() if not k.startswith("TN_") and
           k not in {"INCLUDE", "LIB", "LIBPATH", "VSINSTALLDIR"}}
    env["PATH"] = str(Path(os.environ["SystemRoot"]) / "System32")
    return record(args, work, env, "windows-gnu", b"\x64\x86")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tn", type=Path)
    parser.add_argument("toolchain", type=Path)
    parser.add_argument("dest", type=Path)
    parser.add_argument("--providers", nargs=2, required=True, metavar=("DIR", "SHA256"))
    parser.set_defaults(driver="llvm-mingw", target=None)
    args = parser.parse_args()
    args.dest = args.dest.resolve()
    with tempfile.TemporaryDirectory(dir=args.dest.parent) as tmp:
        print(prepare(args, Path(tmp)))
