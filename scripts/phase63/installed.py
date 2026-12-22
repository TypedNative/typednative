"""Build and execute the installed glibc distribution on the existing Ubuntu guest."""
import argparse
import hashlib
from itertools import chain
import io
import os
from pathlib import Path
import subprocess
import sys
import tarfile

from release_cases import fixtures, verify_guest
from install import MANIFEST, legal_files, manifest, sources
from provider import ROOT, TLS, pin
sys.path.insert(0, str(ROOT / "scripts"))
from qemu_linux import boot_image, guest_command, DEFAULT_HOME
from linux_matrix import MODES

class Payload:
    def __init__(self, name, data):
        self.name = name
        self.data = data

    def read_bytes(self):
        return self.data


def package(tn, bundles):
    buffer = io.BytesIO()
    checks = []
    with tarfile.open(fileobj=buffer, mode="w") as tar:
        def add(name, data, mode=0o644):
            item = tarfile.TarInfo(name)
            item.mode = mode
            item.size = len(data)
            tar.addfile(item, io.BytesIO(data))
            checks.append(hashlib.sha256(data).hexdigest() + "  " + name + "\n")

        compiler = tn.read_bytes()
        add("bin/tn", compiler, 0o755)
        provider = {}
        for name, path, expected in chain(sources(TLS, ROOT / "third_party/cares"), legal_files(ROOT)):
            data = path.read_bytes()
            if hashlib.sha256(data).hexdigest() != expected:
                raise ValueError(name)
            add(name, data)
            provider[name] = expected
        add(MANIFEST, manifest(hashlib.sha256(compiler).hexdigest(), provider, "bin/tn"))
        for opt in (0, 2) if bundles is not None else ():
            bundle = bundles / f"linux{opt}"
            record = bundle.with_suffix(".pin").read_bytes()
            if pin(bundle) != record.decode().strip():
                raise ValueError(bundle)
            add(bundle.name + ".pin", record)
            for p in sorted(bundle.rglob("*")):
                if p.is_file():
                    add(p.relative_to(bundles).as_posix(), p.read_bytes())
        add("checksums", "".join(checks).encode())
    print("Linux package SHA256", hashlib.sha256(buffer.getbuffer()).hexdigest(), flush=True)
    return Payload("install.tar", buffer.getvalue())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tn", required=True, type=Path)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--bundles", type=Path)
    mode.add_argument("--distribution", action="store_true", help="build both providers from installed sources")
    parser.add_argument("--home", type=Path, default=Path(os.environ.get("TN_VM_HOME", DEFAULT_HOME)))
    parser.add_argument("--release", action="store_true", help="include all Phase 63 public fixtures")
    args = parser.parse_args()
    if args.release and not args.bundles:
        parser.error("--release requires --bundles")
    files = sorted((args.home / "net-gate/ubuntu/packages").glob("*.deb"))
    if args.distribution:
        script = Path(__file__).with_name("distribution.sh")
        files += [package(args.tn, None), script.with_suffix(".tn"),
                  Payload("run.sh", script.read_bytes().replace(b"\r\n", b"\n"))]
    elif args.release:
        cases = fixtures()
        script = Path(__file__).with_name("installed.sh").read_bytes().replace(b"\r\n", b"\n")
        files += [package(args.tn, args.bundles), Payload("run.sh", script),
                  Payload("release.list", (" ".join(p.stem for p in cases) + "\n").encode()), *cases]
    else:
        script = Path(__file__).with_name("installed.sh").read_bytes().replace(b"\r\n", b"\n")
        files += [package(args.tn, args.bundles), Payload("run.sh", script),
                  ROOT / "manual/examples/archive_crypto.tn"]
        files += [ROOT / "crates/driver/tests" / f"phase63_{name}.tn" for name in ("archive", "crypto", "binary")]
        files += [ROOT / "tests/layers" / f"{name}.tn" for name in ("core_io_completion", "index_address_fixed_field", "binary_read_u32")]
    with boot_image(args.home, files) as image:
        command = guest_command(args.home, image, "all", memory=4096, cpus=6)
        with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
                              errors="replace", stdin=subprocess.DEVNULL) as guest:
            markers = []
            executed = []
            for line in guest.stdout:
                print(line, end="", flush=True)
                if line.startswith("ok "):
                    executed.append(line.strip())
                if line.startswith(("passed ", "TN_VM_EXIT=")):
                    markers.append(line.strip())
            verify_guest(guest.wait(), markers, executed, MODES, args.release)


if __name__ == "__main__":
    main()
