"""I9 Linux gate. The guest runs only the native manager and the signed SDK."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "phase63"))
from installed import Payload
from qemu_linux import boot_image, guest_command

RUN = b"""set -eu
cd /gate
for deb in ./*.deb; do dpkg-deb -x "$deb" /; done
test -x /bin/sh || ln -s /usr/bin/dash /bin/sh
test -x /usr/bin/clang || ln -s clang-18 /usr/bin/clang
export LC_ALL=C HOME=/tmp TN_DAEMON=0 TN_INCR_DIR=/tmp/incr TN_RUNTIME_CACHE_DIR=/tmp/rt
for tool in python python3 ssh-keygen minisign git; do
    if command -v "$tool"; then exit 1; fi
done
chmod +x ./tn-sdk
p=/tmp/managed
tn=$p/sdk/bin/tn
./tn-sdk install --prefix "$p" --version v0.0.1 --offline /gate
test -s /tmp/.profile
"$tn" sdk list --json
"$tn" sdk update 0.0.1 --offline /gate
cp SHA256SUMS good
echo bad >> SHA256SUMS
if "$tn" sdk update 0.0.1 --offline /gate; then exit 1; fi
mv good SHA256SUMS
cp v0.0.1.tag good
cp invalid.tag v0.0.1.tag
if "$tn" sdk update 0.0.1 --offline /gate; then exit 1; fi
mv good v0.0.1.tag
# Recreate the old single-version prefix from the authenticated installation.
mv "$p" /tmp/first
mkdir "$p"
mv /tmp/first/versions/0.0.1/sdk "$p/"
cp single.json "$p/receipt.json"
./tn-sdk migrate --prefix "$p"
# Reproduce a format 2 Python launcher inventory without installing Python.
mv "$p" /tmp/second
mkdir -p "$p/sdk/bin" "$p/manager"
mv /tmp/second/versions /tmp/second/active "$p/"
echo launcher > "$tn"
echo manager > "$p/manager/manager.py"
cp multi.json "$p/receipt.json"
./tn-sdk migrate --prefix "$p"
./tn-sdk migrate --prefix "$p"
"$tn" sdk use 0.0.1
"$tn" +0.0.1 --version
for opt in -O0 -O2; do
 for gc in '' '--no-gc'; do
    "$tn" build /gate/runtime.tn "$opt" $gc -o /tmp/hello
    test "$(/tmp/hello)" = ok
    echo "passed $opt $gc"
 done
done
./tn-sdk uninstall --prefix "$p"
test ! -e "$p"
test ! -s /tmp/.profile
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vm", type=Path)
    parser.add_argument("manager", type=Path)
    parser.add_argument("offline", type=Path)
    args = parser.parse_args()
    target = "x86_64-unknown-linux-gnu"
    files = list((args.vm / "net-gate/ubuntu/packages").glob("*.deb"))
    files.extend(args.offline / n for n in ("SHA256SUMS", "SHA256SUMS.minisig", "verified.json",
                                           "v0.0.1.tag", f"tn-0.0.1-{target}.tar"))
    report = json.loads((args.offline / "verified.json").read_bytes())
    state = dict(prefix="/tmp/managed", path=True)
    single = dict(state, tag="v0.0.1", revision=report["revision"],
                  manifest=report["targets"][target]["manifest"])
    multi = dict(state, format=2, files={"sdk/bin/tn": hashlib.sha256(b"launcher\n").hexdigest(),
                                       "manager/manager.py": hashlib.sha256(b"manager\n").hexdigest()})
    bad = bytearray((args.offline / "v0.0.1.tag").read_bytes())
    # Preserve the signed message and armor, change one signature byte.
    at = bad.index(b"-----END SSH SIGNATURE") - 12
    bad[at] = ord("A") if bad[at] != ord("A") else ord("B")
    files.extend([Payload("invalid.tag", bytes(bad)), Payload("tn-sdk", args.manager.read_bytes()), HERE / "runtime.tn",
                  Payload("single.json", json.dumps(single).encode()),
                  Payload("multi.json", json.dumps(multi).encode()), Payload("run.sh", RUN)])
    with boot_image(args.vm, files) as image:
        result = subprocess.run(guest_command(args.vm, image, "all", memory=4096, cpus=4),
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=1200,
                                text=True, errors="replace")
    print(result.stdout)
    if result.returncode or "TN_VM_EXIT=0" not in result.stdout or result.stdout.count("passed -O") != 4:
        raise SystemExit("native SDK manager gate failed")


if __name__ == "__main__":
    main()
