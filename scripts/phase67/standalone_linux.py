"""Run the standalone SDK in the stock base image without development packages."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import threading

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "phase63"))
from installed import Payload, boot_image, guest_command
from install import digest

RUN = b"""set -eu
cd /gate
export HOME=/tmp TN_DAEMON=0 TN_RUNTIME_CACHE_DIR=/tmp/rt TN_INCR_DIR=/tmp/inc
for name in clang gcc cc ld lld zig cargo rustc python3 git minisign ssh-keygen; do
    if command -v "$name"; then echo "unexpected host tool $name"; exit 1; fi
done
test ! -e /usr/include/stdio.h
mkdir -p '/opt/clean sdk'
tar xf sdk.tar -C '/opt/clean sdk'
tn='/opt/clean sdk/bin/tn'
./tn-sdk --help
"$tn" doctor --json
for opt in -O0 -O2; do
    for mode in gc owned; do
        args=''
        if test "$mode" = owned; then args=--no-gc; fi
        "$tn" build runtime.tn "$opt" $args -o /tmp/hello
        test "$(/tmp/hello)" = ok
        test "$("$tn" run runtime.tn "$opt" $args)" = ok
        echo "passed $opt $mode"
    done
done
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("vm", "archive", "manager"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    report = json.loads(args.archive.with_suffix(".json").read_bytes())
    if digest(args.archive) != report["tar"] or digest(args.manager) != report["manager"]:
        raise ValueError("changed gate input")
    files = [Payload("sdk.tar", args.archive.read_bytes()), Payload("tn-sdk", args.manager.read_bytes()),
             HERE / "runtime.tn", Payload("run.sh", RUN)]
    with boot_image(args.vm, files) as image:
        cmd = guest_command(args.vm, image, "all", memory=6144, cpus=4)
        with subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, errors="replace") as guest:
            timer = threading.Timer(2400, guest.kill)
            timer.start()
            markers = []
            for line in guest.stdout:
                if line.strip():
                    print(line.rstrip(), flush=True)
                if line.startswith(("passed ", "TN_VM_EXIT=")):
                    markers.append(line.strip())
            expected = [f"passed {opt} {mode}" for opt in ("-O0", "-O2") for mode in ("gc", "owned")]
            status = guest.wait()
            timer.cancel()
            if status or markers != expected + ["TN_VM_EXIT=0"]:
                raise SystemExit("incomplete standalone matrix")


if __name__ == "__main__":
    main()
