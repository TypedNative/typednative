"""Test the managed extension command in a diskless Ubuntu guest with a recording Code CLI."""
import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "phase63"))
from installed import Payload, boot_image, guest_command

SCRIPT = b"""set -eu
export HOME=/tmp TN_DAEMON=0 TN_RUNTIME_CACHE_DIR=/tmp/rt TN_INCR_DIR=/tmp/inc
cd /gate
if test -f ./tests; then ./tests; fi
prefix='/tmp/test profile'
./tn-sdk install --version 0.0.2 --offline /gate --prefix "$prefix" --no-path
tn="$prefix/sdk/bin/tn"
vsix=typednative-linux-x64-0.1.0.vsix
install() { "$tn" sdk vscode --offline /gate; }
if install; then exit 1; fi
mkdir /tmp/cli
export PATH=/tmp/cli:$PATH
cat >/tmp/cli/code <<'EOF'
#!/bin/sh
set -eu
echo called >>/tmp/invocations
if test "$1" = --install-extension; then
    test "$2" = typednative-linux-x64-0.1.0.vsix
    test "$PWD" != /gate
    test -s "$2"
    echo "$PWD" >/tmp/stage
elif test "$1" = --list-extensions && test "$2" = --show-versions; then
    echo typednative.typednative@0.1.0
else
    exit 1
fi
EOF
chmod +x /tmp/cli/code
mv "$vsix.minisig" good
cp SHA256SUMS.minisig "$vsix.minisig"
if install; then exit 1; fi
mv good "$vsix.minisig"
mv "$vsix" original
echo corrupt >"$vsix"
if install; then exit 1; fi
mv original "$vsix"
test ! -e /tmp/invocations
install
test "$(wc -l </tmp/invocations)" -eq 2
test ! -e "$(cat /tmp/stage)"
"$tn" doctor
./tn-sdk uninstall --prefix "$prefix"
test ! -e "$prefix"
echo 'Managed extension checks passed'
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("vm", "manager", "release"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--tests", type=Path)
    parser.add_argument("--whpx", action="store_true")
    args = parser.parse_args()
    files = [Payload("run.sh", SCRIPT), Payload("tn-sdk", args.manager.read_bytes())]
    if args.tests:
        files.append(Payload("tests", args.tests.read_bytes()))
    files.extend(args.release / name for name in (
        "verified.json", "SHA256SUMS", "SHA256SUMS.minisig", "v0.0.2.tag",
        "tn-0.0.2-x86_64-unknown-linux-gnu.tar.zst", "typednative-linux-x64-0.1.0.vsix",
        "typednative-linux-x64-0.1.0.vsix.minisig"))
    with boot_image(args.vm, files) as image:
        cmd = guest_command(args.vm, image, "all", memory=4096)
        if args.whpx:
            cmd[cmd.index("-accel") + 1] = "whpx"
        result = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=360)
    print(result.stdout.decode(errors="replace"))
    if result.returncode or b"TN_VM_EXIT=0" not in result.stdout or b"Managed extension checks passed" not in result.stdout:
        raise SystemExit("Linux extension checks failed")


if __name__ == "__main__":
    main()
