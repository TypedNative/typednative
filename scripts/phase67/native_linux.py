"""Validate an I6 pack using the native Linux compiler and the shared Ubuntu image."""
import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "phase63"))
from installed import Payload, package
from qemu_linux import boot_image, guest_command


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vm", type=Path)
    parser.add_argument("tn", type=Path)
    parser.add_argument("tls", type=Path, help="pinned phase63/provider.py bundles")
    parser.add_argument("--sdk", action="store_true", help="replay through a fresh SDK installation")
    args = parser.parse_args()
    files = list((args.vm / "net-gate/ubuntu/packages").glob("*.deb"))
    files.extend(p for p in (args.vm / "phase64").glob("*.deb")
                 if "python" in p.name or "expat" in p.name)
    if args.sdk:
        files.extend([HERE / "sdk_native.py", HERE.parent / "phase63/install.py",
                      HERE.parent / "phase64/reproduce.py", HERE.parent / "phase64/lifecycle.py",
                      HERE.parents[1] / "crates/driver/tests/phase63_binary.tn"])
    files.extend([package(args.tn, args.tls), HERE.parent / "phase63/distribution.tn",
                  HERE / "runtime.tn", HERE / "native_pack.py", Payload("run.sh", b"""set -eu
cd /gate
for deb in ./*.deb; do dpkg-deb -x "$deb" /; done
test -x /bin/sh || ln -s /usr/bin/dash /bin/sh
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
mkdir /opt/i6
tar xf install.tar -C /opt/i6
cd /opt/i6
sha256sum -c --quiet checksums
export LC_ALL=C HOME=/tmp TN_TLS_PROFILE=portable
if test -f /gate/sdk_native.py; then
    mkdir -p /tmp/src/crates/driver/tests /tmp/src/scripts/phase63
    cp /gate/phase63_binary.tn /tmp/src/crates/driver/tests/
    cp /gate/distribution.tn /tmp/src/scripts/phase63/
    cp share/typednative/licenses/* /tmp/src/
    ln -s /opt/i6/share/typednative /tmp/src/third_party
    mkdir -p /tmp/src/scripts/phase67 /tmp/src/scripts/phase64
    cp /gate/install.py /tmp/src/scripts/phase63/
    cp /gate/lifecycle.py /gate/reproduce.py /tmp/src/scripts/phase64/
    cp /gate/sdk_native.py /gate/native_pack.py /gate/runtime.tn /tmp/src/scripts/phase67/
    python3.12 -B /tmp/src/scripts/phase67/sdk_native.py --help
    python3.12 -B /tmp/src/scripts/phase67/native_pack.py bin/tn /tmp/out /gate/runtime.tn /gate/distribution.tn --tls /opt/i6 --validate-sdk /tmp/src
else
    python3.12 -I -B /gate/native_pack.py bin/tn /tmp/out /gate/runtime.tn /gate/distribution.tn --tls /opt/i6
fi
""")])
    with boot_image(args.vm, files) as image:
        cmd = guest_command(args.vm, image, "all", memory=4096, cpus=4)
        with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, errors="replace") as guest:
            complete = False
            count = 0
            for line in guest.stdout:
                if line.strip():
                    print(line.rstrip(), flush=True)
                count += line.startswith("installed " if args.sdk else "packed ")
                complete |= line.strip() == "TN_VM_EXIT=0"
            if guest.wait() or not complete or count != 8:
                raise SystemExit("Linux native package test failed")


if __name__ == "__main__":
    main()
