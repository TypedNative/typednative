"""Verify signed rehearsal inputs and run the first-project clean guest gates."""
import argparse
import io
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "phase67"))
from standalone_linux import Payload, sdk_guest


def inputs(args):
    folder = args.release.resolve()
    repo = args.rehearsal.resolve()
    if not repo.is_relative_to(HERE.parents[1] / "target") or not (repo / ".git/rehearsal").is_file():
        raise ValueError("expected disposable signer checkout")
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=HERE, text=True).strip()
    subprocess.run([sys.executable, "-B", repo / "scripts/phase65/sign.py", "verify", folder,
                    "v0.0.2", "--revision", revision], cwd=repo, check=True)
    expected = subprocess.check_output(["git", "cat-file", "tag", "refs/tags/v0.0.2"], cwd=repo)
    if (folder / "v0.0.2.tag").read_bytes() != expected:
        raise ValueError("offline tag differs from the verified tag")
    yield from (folder / name for name in ["SHA256SUMS", "SHA256SUMS.minisig", "verified.json", "v0.0.2.tag"])
    suffix = ".zst" if "compression" in json.loads((folder / "verified.json").read_bytes()) else ""
    if args.linux:
        yield folder / "tn-sdk-0.0.2-linux-x64"
        yield folder / ("tn-0.0.2-x86_64-unknown-linux-gnu.tar" + suffix)
    else:
        yield folder / "tn-sdk-0.0.2-windows-x64.exe"
        yield folder / ("tn-0.0.2-x86_64-pc-windows-msvc.tar" + suffix)


def linux(args, paths):
    script = (HERE / "linux.sh").read_bytes().replace(b"\r\n", b"\n")
    with sdk_guest(args.linux, [*paths, Payload("run.sh", script)], args.whpx) as cmd:
        with args.log.open("wb") as log:
            subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, check=True, timeout=1800)
    lines = args.log.read_text(errors="replace").splitlines()
    if "TN_VM_EXIT=0" not in lines or "TN_68_OK" not in lines:
        raise RuntimeError(f"guest failed, see {args.log}")


def windows(dest, paths):
    import pycdlib
    disc = pycdlib.PyCdlib()
    disc.new(interchange_level=3, joliet=3)
    for index, path in enumerate(paths):
        disc.add_file(str(path), iso_path=f"/FILE{index}.BIN;1", joliet_path="/" + path.name)
    script = (HERE / "windows.cmd").read_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")
    disc.add_fp(io.BytesIO(script), len(script), iso_path="/GATE.CMD;1", joliet_path="/GATE.CMD")
    with dest.open("xb") as out:
        disc.write_fp(out)
    disc.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rehearsal", type=Path)
    parser.add_argument("release", type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--linux", type=Path)
    mode.add_argument("--windows-iso", type=Path)
    parser.add_argument("--log", type=Path)
    parser.add_argument("--whpx", action="store_true")
    args = parser.parse_args()
    if args.linux:
        if not args.log:
            parser.error("use --log for Linux")
        linux(args, list(inputs(args)))
    else:
        windows(args.windows_iso, list(inputs(args)))
