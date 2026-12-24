"""Build the Linux SDK from the candidate's packager and include the glibc terms."""
import argparse
from itertools import chain
import json
from pathlib import Path
import subprocess
import sys
import tomllib

LGPL = Path(__file__).with_name("LGPL-2.1.txt")
LGPL_SHA = "dc626520dcd53a22f727af3ee42c770e56c97a64fe3adb063799d8ab032fe551"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("tn", "manager", "toolchain", "dest"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--providers", nargs=2, required=True)
    parser.add_argument("--zig-runtimes", nargs=2, required=True)
    parser.set_defaults(candidate=True)
    args = parser.parse_args()
    root = Path.cwd()
    sys.path.insert(0, str(root / "scripts/phase67"))
    import standalone as sdk

    if sdk.ROOT != root or subprocess.check_output(["git", "status", "--porcelain"]):
        raise ValueError("expected a clean candidate checkout")
    if sdk.digest(LGPL) != LGPL_SHA or args.dest.exists() or args.dest.suffix != ".tar":
        raise ValueError("check the LGPL text and use a fresh TAR destination")
    folder, pin = args.providers
    sdk.validate(Path(folder), pin, "linux-gnu")
    files = chain(sdk.standalone(args, sdk.LINUX),
                  [(sdk.AUDIT + "licenses/LGPL-2.1.txt", LGPL.read_bytes(), 0o644)])
    info = sdk.package(root, args.tn, sdk.LINUX, args.dest,
                       native=(Path(folder), pin), extra=files)
    info.update(target=sdk.LINUX, manager=sdk.digest(args.manager),
                bytes=args.dest.stat().st_size,
                revision=sdk.output("git", "rev-parse", "HEAD"),
                version=tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"])
    args.dest.with_suffix(".json").write_text(json.dumps(info, sort_keys=True, indent=2), encoding="utf8")


if __name__ == "__main__":
    main()
