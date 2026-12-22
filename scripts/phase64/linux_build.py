"""Rebuild the compiler twice inside the existing diskless Ubuntu guest."""
import argparse
import hashlib
import io
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import urllib.request

from reproduce import ROOT, LINUX, output

sys.path.insert(0, str(ROOT / "scripts"))
from qemu_linux import DEFAULT_HOME, boot_image, guest_command


class Payload:
    def __init__(self, name, data):
        self.name = name
        self.data = data

    def read_bytes(self):
        return self.data


# SHA-256 from the installed Rust release manifest for x86_64-unknown-linux-gnu.
COMPONENTS = {
    "rustc": "e8e8f0a79da23a7526aea34f2da59e96ea8f51e4ef5e5a3831f71f41e63a495e",
    "rust-std": "27c6ff8ce7d6a968dc98c74e0c214a92a1e7b61d7c2b027189040bc649a4bdc1",
    "cargo": "f0a81f7ea2e3238e85fadb3b9f5bc03111ed368697a04dd350567f6ed836d638",
}


def rust_tools(cache, fetch):
    cache.mkdir(exist_ok=True, parents=True)
    for name, expected in COMPONENTS.items():
        path = cache / f"{name}-1.100.1-{LINUX}.tar.xz"
        if fetch and not path.exists():
            url = "https://static.rust-lang.org/dist/2026-11-27/" + path.name
            with urllib.request.urlopen(url, timeout=120) as response:
                blob = response.read()
            if hashlib.sha256(blob).hexdigest() != expected:
                raise ValueError(f"untrusted download: {name}")
            with path.open("xb") as stream:
                stream.write(blob)
        blob = path.read_bytes()
        if hashlib.sha256(blob).hexdigest() != expected:
            raise ValueError(path)
        # Expand on the host, omitting documentation and installer files.
        data = io.BytesIO()
        with tarfile.open(fileobj=io.BytesIO(blob), mode="r:xz") as archive, \
                tarfile.open(fileobj=data, mode="w") as dest:
            for entry in archive:
                parts = entry.name.split("/", 2)
                if len(parts) == 3 and entry.isfile() and parts[2].startswith(("bin/", "lib/")):
                    source = archive.extractfile(entry)
                    entry.name = parts[2]
                    dest.addfile(entry, source)
        yield Payload(name + ".tar", data.getvalue())


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--rev", default="HEAD")
    p.add_argument("--fetch", action="store_true")
    p.add_argument("--home", type=Path, default=Path(os.getenv("TN_VM_HOME", DEFAULT_HOME)))
    p.add_argument("--tools-only", action="store_true")
    args = p.parse_args()
    home = args.home.resolve()
    rev = output("git", "rev-parse", "--verify", "--end-of-options", args.rev + "^{commit}")
    print("revision", rev, flush=True)
    files = sorted((home / "net-gate/ubuntu/packages").glob("*.deb"))
    files.extend(rust_tools(home / "phase64", args.fetch))
    files += [Payload("source.tar", subprocess.check_output(["git", "archive", rev], cwd=ROOT)),
              Payload("run.sh", Path(__file__).with_suffix(".sh").read_bytes().replace(b"\r\n", b"\n"))]
    mode = "tools" if args.tools_only else "build"
    with boot_image(home, files) as image:
        cmd = guest_command(home, image, mode, cpus=5, memory=6144)
        markers = []
        with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              stdin=subprocess.DEVNULL, text=True, errors="replace") as guest:
            for line in guest.stdout:
                print(line, end="", flush=True)
                if line.startswith(("passed ", "TN_VM_EXIT=")):
                    markers.append(line.strip())
            if guest.wait() or markers != ["passed " + mode, "TN_VM_EXIT=0"]:
                raise SystemExit(f"Incomplete guest run: {markers}")


if __name__ == "__main__":
    main()
