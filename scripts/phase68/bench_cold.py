"""Measure a signed Linux install and first run on a fresh guest per sample."""
import argparse
from pathlib import Path
import statistics
import subprocess

from guest import Payload, inputs, sdk_guest

RUN = b"""set -eu
cd /gate
export HOME=/tmp TN_DAEMON=0 TN_RUNTIME_CACHE_DIR=/tmp/rt TN_INCR_DIR=/tmp/inc
prefix='/tmp/managed sdk'
test ! -e "$HOME/.cache/zig"
test ! -e "$prefix"
mkfifo /tmp/output
while IFS= read -r line; do
    case "$line" in "SDK launcher "*) date +%s%N >/tmp/activated ;; esac
    echo "$line"
done </tmp/output &
reader=$!
start=$(date +%s%N)
./tn-sdk-0.0.2-linux-x64 install --version 0.0.2 --offline /gate --prefix "$prefix" --no-path >/tmp/output
end=$(date +%s%N)
wait "$reader"
activated=$(cat /tmp/activated)
tn="$prefix/sdk/bin/tn"
cd /tmp
"$tn" init hello
cd hello
first=$(date +%s%N)
test "$("$tn" run)" = 'Hello, TypedNative'
ran=$(date +%s%N)
echo sample "$((activated-start))" "$((end-activated))" "$((end-start))" "$((ran-first))"
if test -d "$prefix/versions/0.0.2/sdk/bin/native/linux-gnu/tn-rt"; then
    test -z "$(find "$HOME/.cache/zig" -name 'lib*rt.a' -print)"
fi
"$tn" doctor --json
cd /tmp
/gate/tn-sdk-0.0.2-linux-x64 uninstall --prefix "$prefix"
test ! -e "$prefix"
"""


def measure(args):
    paths = list(inputs(args))
    samples = []
    for i in range(args.rounds):
        log = args.log.with_name(f"{args.log.stem}-{i + 1}.log")
        with sdk_guest(args.linux, [*paths, Payload("run.sh", RUN)], args.whpx) as cmd, log.open("wb") as out:
            subprocess.run(cmd, stdout=out, stderr=subprocess.STDOUT, check=True, timeout=360)
        lines = log.read_text(errors="replace").splitlines()
        if "TN_VM_EXIT=0" not in lines:
            raise RuntimeError(f"failed cold install, see {log}")
        row, = [line for line in lines if line.startswith("sample ")]
        sample = [int(value) / 1e9 for value in row.split()[1:]]
        if len(sample) != 4 or min(sample) <= 0:
            raise ValueError(f"invalid timing in {log}")
        samples.append(sample)
        print("activate, doctor, install, first run (seconds)", sample, flush=True)
    print("medians", [statistics.median(values) for values in zip(*samples)])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("rehearsal", "release", "linux", "log"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--whpx", action="store_true")
    parser.add_argument("--rounds", type=int, default=3)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("need at least one round")
    measure(args)
