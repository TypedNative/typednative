"""Exercise the packaged Linux LSP on the existing diskless glibc guest."""
import argparse
from pathlib import Path
import subprocess
import sys

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS / "phase67"))
from standalone_linux import Payload, sdk_guest

RUN = b"""set -eu
for pkg in *.deb; do dpkg-deb -x "$pkg" /; done
export HOME=/tmp
python3.12 -I -B check-vsix.py server.vsix linux-x64 --smoke
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vm", type=Path)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--whpx", action="store_true")
    args = parser.parse_args()
    files = [Payload("run.sh", RUN), Payload("server.vsix", args.archive.read_bytes()),
             SCRIPTS.parent / "editors/vscode/scripts/check-vsix.py"]
    files.extend(p for p in (args.vm / "phase64").glob("*.deb")
                 if "python" in p.name or "expat" in p.name)
    with sdk_guest(args.vm, files, args.whpx) as cmd:
        result = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=300)
    print(result.stdout.decode(errors="replace")[-2000:])
    if result.returncode or not all(msg in result.stdout for msg in
                                    (b"linux-x64, LSP smoke=True", b"TN_VM_EXIT=0")):
        raise SystemExit("Linux VSIX check failed")


if __name__ == "__main__":
    main()
