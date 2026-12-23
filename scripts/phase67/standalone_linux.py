"""Run the standalone SDK in the stock base image without development packages."""
import argparse
from contextlib import contextmanager
import json
from pathlib import Path
import subprocess
import sys
import threading

from provider_gate import program

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "phase63"))
from installed import Payload, boot_image, guest_command
from install import digest

SETUP = b"""set -eu
cd /gate
# Bring up loopback only. No NIC, compiler or development package is added.
for pkg in *.deb; do dpkg-deb -x "$pkg" /; done
ip link set lo up
ip addr replace 127.0.0.1/8 dev lo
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
"""

RUN = SETUP + b"""for opt in -O0 -O2; do
    for mode in gc owned; do
        args=''
        if test "$mode" = owned; then args=--no-gc; fi
        "$tn" build runtime.tn "$opt" $args -o /tmp/hello
        test "$(/tmp/hello)" = ok
        test "$("$tn" run runtime.tn "$opt" $args)" = ok
        for profile in portable asm; do
            echo "building providers $opt $mode $profile"
            TN_NATIVE_LOG=1 TN_TLS_PROFILE=$profile "$tn" build providers.tn "$opt" $args -o /tmp/providers 2>/tmp/log || { cat /tmp/log; exit 1; }
            grep "native-pack hit tls-$profile-" /tmp/log
            : >/tmp/server
            /tmp/providers >/tmp/server &
            pid=$!
            for tick in $(seq 1 200); do
                test -s /tmp/server && break
                sleep 0.05
            done
            port=$(head -1 /tmp/server)
            test -n "$port"
            /tmp/providers "$port" >/tmp/client
            wait "$pid"
            cat /tmp/client /tmp/server
            exchange='false
true
true
true
false
true'
            test "$(cat /tmp/client)" = "dns-crypto-ok
rejected
$exchange"
            test "$(cat /tmp/server)" = "$port
client-required
$exchange"
        done
        echo "passed $opt $mode"
    done
done
for mode in gc owned; do
    args=''
    if test "$mode" = owned; then args=--no-gc; fi
    for profile in auto portable asm; do
        TN_NATIVE_LOG=1 TN_TLS_PROFILE=$profile "$tn" build bench_profiles.tn -O2 $args -o "/tmp/$profile" 2>/tmp/log || { cat /tmp/log; exit 1; }
        echo "profile $mode $profile"
        grep "native-pack hit tls-" /tmp/log
    done
    for profile in portable asm; do
        "/tmp/$profile" >/tmp/times
        test "$(wc -l </tmp/times)" = 9
        echo "bench $mode $profile $(sort -n /tmp/times | sed -n '5p')"
    done
done
"""


@contextmanager
def sdk_guest(vm, files, whpx):
    packages = vm / "net-gate/ubuntu/packages"
    for name in ("iproute2", "libbpf1", "libelf1t64", "libmnl0", "libxtables12", "libbsd0"):
        pkg, = packages.glob(name + "_*_amd64.deb")
        files.append(pkg)
    with boot_image(vm, files) as image:
        cmd = guest_command(vm, image, "all", memory=6144, cpus=4)
        if whpx:
            cmd[cmd.index("-accel") + 1] = "whpx"
        yield cmd


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("vm", "archive", "manager"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--whpx", action="store_true")
    args = parser.parse_args()
    report = json.loads(args.archive.with_suffix(".json").read_bytes())
    if digest(args.archive) != report["tar"] or digest(args.manager) != report["manager"]:
        raise ValueError("changed gate input")
    files = [Payload("sdk.tar", args.archive.read_bytes()), Payload("tn-sdk", args.manager.read_bytes()),
             HERE / "runtime.tn", HERE / "bench_profiles.tn", Payload("providers.tn", program()), Payload("run.sh", RUN)]
    with sdk_guest(args.vm, files, args.whpx) as cmd:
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
