#!/bin/sh
set -eu
cd "$(dirname "$0")"
case "${2:-both}" in
    both) opts="O0 O2" ;;
    O0|O2) opts=$2 ;;
    *) exit 2 ;;
esac
for opt in $opts; do
    timeout 60 "./h2-$opt-gc"
    for gc in gc no-gc; do
        mode="$opt-$gc"
        TN_OS_FAULT_PIDFD=0 timeout 90 "./os_pipeline-$mode" "$PWD/child-O0-gc"
        report=$(TN_OS_FAULT_PIDFD=1 timeout 90 "./os_pipeline-$mode" "$PWD/child-O0-gc" 2>&1) || {
            echo "forced fallback failed for $mode: $report" >&2
            exit 1
        }
        if ! printf '%s\n' "$report" | grep -Fxq 'pipeline: adaptive wait without pidfd'; then
            echo "pipeline fallback not observed for $mode" >&2
            exit 1
        fi
        echo "verified adaptive wait $mode"
        if [ -f "./os_stress-$mode" ]; then
            timeout 330 "./os_stress-$mode" "$PWD/child-O0-gc"
        fi
        echo "passed $mode"
    done
done
