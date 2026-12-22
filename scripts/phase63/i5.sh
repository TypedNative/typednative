#!/bin/sh
set -eu
mkdir -p /tmp/i5
mount -t tmpfs -o size=64m tmpfs /tmp/i5
cd /tmp/i5
for opt in O0 O2; do
    case "${2:-both}" in both|"$opt") ;; *) continue ;; esac
    for gc in gc no-gc; do
        mode="$opt-$gc"
        for program in varint binary frames archive zip tar brotli fastlanes alp fsst queries ct; do
            echo "running $program-$mode"
            "/gate/phase63_$program-$mode" > actual.txt || { rc=$?; echo "failed $program $mode status $rc"; exit $rc; }
            test "$(cat actual.txt)" = ok
        done
        echo "passed $mode"
    done
done
