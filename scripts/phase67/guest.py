"""Execute probe.py --cross-linux artifacts and a native Clang reference in the glibc VM."""
import argparse
from pathlib import Path
import subprocess
import sys

from probe import ROOT, CASES

sys.path.insert(0, str(ROOT / "scripts"))
from qemu_linux import boot_image, guest_command


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vm", type=Path, help="prepared linux-vm directory")
    parser.add_argument("home", type=Path, help="reusable VM image directory")
    args = parser.parse_args()
    work = ROOT / "target/phase67/probe"
    script = work / "run.sh"
    script.write_text("""set -eu
cd /gate
for deb in ./*.deb; do dpkg-deb -x "$deb" /; done
test -x /bin/sh || ln -s /usr/bin/dash /bin/sh
export HOME=/tmp
python3.12 -I -B probe.py --guest
""", newline="\n")
    files = [script, Path(__file__).with_name("probe.py")]
    files.extend(p for p in (args.vm / "phase64").glob("*.deb")
                 if "python" in p.name or "expat" in p.name)
    files.extend((args.vm / "net-gate/ubuntu/packages").glob("*.deb"))
    for mode in CASES:
        files.append(work / f"{mode}.c")
        for opt in ("-O0", "-O2"):
            files.extend([work / f"linux-{mode}{opt}.ll", work / f"zig-linux-{mode}{opt}.exe"])
    with boot_image(args.home, files) as image:
        cmd = guest_command(args.vm, image, "all", memory=4096, cpus=4)
        result = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=900)
        print(result.stdout.decode(errors="replace")[-3000:])
        if result.returncode or b"TN_VM_EXIT=0" not in result.stdout:
            raise SystemExit("Linux gate failed")


if __name__ == "__main__":
    main()
