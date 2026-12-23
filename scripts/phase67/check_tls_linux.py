"""Run Linux TLS integration binaries or the standalone allocation probe in QEMU."""
import argparse
import json
from pathlib import Path

from bench_tls import Payload, linux_guest
from profile_tls import counters, marked

TESTS = br"""
export TN_TEST_TN="$tn" TN_TLS_PROFILE=asm
# Two async fixtures need a C helper. Compile it with the installed SDK.
export TN_TEST_ZIG='/opt/clean sdk/bin/native/linux-gnu/zig'
for TN_NET_OPT in -O0 -O2; do
    export TN_NET_OPT
    echo "sync $TN_NET_OPT"
    ./tls --color never --test-threads=2 public_client_server_loopback generic_memory_errors \
        owning_transport_error truncation_poisons mutual_tls_resumes
    echo "async $TN_NET_OPT"
    ./tls_async --color never --test-threads=2
done
"""

PROBE = br"""
export TN_PROBE_CC='/opt/clean sdk/bin/native/linux-gnu/zig'
export TN_ZIG=/gate/probe TN_GC_PROFILE=1 TN_TLS_PROFILE=asm
for opt in -O0 -O2; do
    for mode in gc owned; do
        flags=''
        if test "$mode" = owned; then flags=--no-gc; fi
        TN_NATIVE_LOG=1 "$tn" build marked.tn "$opt" $flags -o /tmp/profile 2>/tmp/log || { cat /tmp/log; exit 1; }
        grep 'native-pack hit tls-asm-' /tmp/log
        : >/tmp/server
        /tmp/profile >/tmp/server 2>/tmp/server.err &
        pid=$!
        for tick in $(seq 1 200); do
            test -s /tmp/server && break
            sleep 0.05
        done
        port=$(head -1 /tmp/server)
        test -n "$port"
        /tmp/profile "$port" >/tmp/client 2>/tmp/client.err
        wait "$pid"
        test "$(tail -1 /tmp/server)" = complete
        test "$(tail -1 /tmp/client)" = complete
        echo "probe $opt $mode"
        grep '^bulk_stats ' /tmp/client.err
        grep '^bulk_stats ' /tmp/server.err
    done
done
"""


def binaries(path):
    found = {}
    for line in path.read_text(encoding="utf-8-sig").splitlines():
        item = json.loads(line)
        name = item.get("target", {}).get("name")
        if name in ("tls", "tls_async") and item.get("executable"):
            found[name] = Path(item["executable"])
    return [Payload(name, found[name].read_bytes()) for name in ("tls", "tls_async")]


def verify(lines, probe, baseline=False):
    if probe:
        for opt in ("-O0", "-O2"):
            for mode in ("gc", "owned"):
                tag = f"probe {opt} {mode}"
                index, = [i for i, line in enumerate(lines) if line == tag]
                for side in ("client", "server"):
                    index += 1
                    print(tag, side, counters(lines[index:index + 1], mode, not baseline))
    else:
        results = [line for line in lines if line.startswith("test result:")]
        if len(results) != 4 or any("ok. 9 passed; 0 failed;" not in s for s in results):
            raise ValueError(f"unexpected TLS test coverage: {results}")
        print(*results, sep="\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    for key in ("vm", "archive", "manager"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--whpx", action="store_true")
    choice = parser.add_mutually_exclusive_group(required=True)
    choice.add_argument("--tests", type=Path, help="cargo test --no-run --message-format=json output")
    choice.add_argument("--probe", type=Path, help="Linux executable built from tls_probe.rs")
    parser.add_argument("--baseline", action="store_true", help="allow 16 KiB requests for a pre-reuse probe")
    args = parser.parse_args()
    if args.baseline and not args.probe:
        parser.error("--baseline requires --probe")
    if args.probe:
        linux_guest(args, PROBE, [Payload("probe", args.probe.read_bytes()), Payload("marked.tn", marked())])
    else:
        linux_guest(args, TESTS, binaries(args.tests))
    verify(args.log.read_text(errors="replace").splitlines(), args.probe, args.baseline)
