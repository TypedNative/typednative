"""Build and test the SDK in an isolated export of a Git tree."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/phase64"))
from reproduce import LINUX, WINDOWS, build, package
from qualify import artifact, guest
from examples import run


def export(tree, root):
    with subprocess.Popen(["git", "archive", tree], stdout=subprocess.PIPE, cwd=ROOT) as git:
        with tarfile.open(fileobj=git.stdout, mode="r|") as archive:
            archive.extractall(root, filter="data")
        if git.wait():
            raise RuntimeError("Git export failed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tree", default="HEAD")
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--qemu", action="store_true")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--native", nargs=2, metavar=("DIRECTORY", "SHA256"),
                        help="include an independently pinned native package for the SDK target")
    args = parser.parse_args()
    if args.qemu and not args.previous:
        parser.error("Guest upgrade checks require --previous")
    tree = subprocess.check_output(["git", "rev-parse", "--verify", "--end-of-options",
                                    args.tree + "^{tree}"], cwd=ROOT, text=True).strip()
    target = LINUX if args.qemu or os.name != "nt" else WINDOWS
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    print("Testing", tree, target, flush=True)
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        root = Path(tmp) / "src"
        root.mkdir()
        export(tree, root)
        dest = out / "sdk.tar"
        native = (Path(args.native[0]).resolve(strict=True), args.native[1]) if args.native else None
        info = package(root, build(root, target), target, dest, native)
        candidate = dest, info["tar"], info["manifest"]
        previous = artifact(args.previous, target) if args.previous else None
        brotli = root / "crates/driver/tests/phase63_brotli.tn"
        if args.qemu:
            guest(previous, candidate, None, False, brotli)
        else:
            run(previous, candidate, out, root / "manual/examples", brotli)
    info.update(tree=tree, target=target, upgrade=bool(previous), backend="llvm",
                modes=["O0 GC", "O0 no-GC", "O2 GC", "O2 no-GC"])
    (out / "passed.json").write_text(json.dumps(info, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    main()
