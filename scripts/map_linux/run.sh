#!/bin/sh
set -eu
cd "$(dirname "$0")"
export LC_ALL=C TN_PARALLEL_WORKERS=4 TN_GC_THRESHOLD=1
unset TN_PARALLEL_SERIAL
ulimit -c 0
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

# qemu_linux.py supplies the suite and optional optimization filter.
case "${1:-all}" in
    all) ;;
    *) echo "unexpected suite: $1" >&2; exit 2 ;;
esac
case "${2:-both}" in
    both) opts="O0 O2" ;;
    O0|O2) opts=$2 ;;
    *) echo "unexpected optimization: $2" >&2; exit 2 ;;
esac

fail() {
    echo "$name: $1" >&2
    cat "$tmp/out" "$tmp/err" >&2
    exit 1
}

sorted() {
    printf '%s\n' "$1" | cut -c"$2" | fold -w "$3" | sort | tr -d '\n'
}

run() {
    name=$1-$mode
    echo "running $name"
    timeout -k 5 120 "./$name" > "$tmp/out" 2> "$tmp/err" || fail "exit $?"
    test ! -s "$tmp/err" || fail "unexpected stderr"
    output=$(cat "$tmp/out")
    # Fixed-width records in the original check-only fixtures. Compare each
    # unordered region separately, including all live handles dropped at exit.
    case "$1" in
        core_collections_map)
            body=${output#5truefalse303110truefalse4}
            test "$body" != "$output" || fail "map update/remove"
            output="$(sorted "$body" 1-4 1)|$(sorted "$body" 5-12 2)|$(sorted "$body" 13-24 3)|$(sorted "$body" 25-26 2)|$(sorted "$body" 27- 2)"
            ;;
        core_collections_set)
            body=${output#truetruetruetruetruefalse5truefalsetruefalse4}
            test "$body" != "$output" || fail "set insert/remove"
            output="$(sorted "$body" 1-4 1)|$(printf %s "$body" | cut -c5-)"
            ;;
    esac
    if [ "${3:-}" = counters ]; then
        events=${output%%|*}
        numbers=${output#*|}
        allocated=${numbers%/*}
        freed=${numbers#*/}
        for number in "$allocated" "$freed"; do
            case "$number" in
                ''|*[!0-9]*) fail "invalid allocation counters" ;;
            esac
        done
        test "$output" = "$events|$allocated/$freed" || fail "invalid output"
        test "$allocated" -gt 0 || fail "missing allocations"
        if [ "$gc" = no-gc ]; then
            test "$allocated" -eq "$freed" || fail "allocation imbalance"
        else
            # Native async task frames have deterministic release under both policies.
            if [ "$1" = channel_async ] || [ "$1" = channel_wait_failures ]; then
                test "$freed" -gt 0 && test "$freed" -le "$allocated" || fail "task lifetime"
            else
                test "$freed" -eq 0 || fail "unexpected explicit free under GC"
            fi
        fi
        echo "$name allocations=$allocated frees=$freed"
    else
        events=$output
    fi
    test "$events" = "$2" || fail "expected $2"
    count=$((count + 1))
}

count=0
for opt in $opts; do
    for gc in gc no-gc; do
        mode="$opt-$gc"
        run channel_async 123 counters
        TN_OS_FAULT_WAIT_JOIN=1 run channel_wait_failures ok counters
        TN_OS_FAULT_WAIT_TASK=1 run channel_wait_failures ok counters
        TN_OS_FAULT_WAIT_PROVIDER=1 run channel_wait_failures ok counters
        run channel_dynamic 1024FIFO17ok23ok counters
        run channel_ownership S12D12C22D22RD324EED42PD52D62 counters
        run channel_recovery SFull12Closed3 counters
        run channel_wait TST2CT1C3E counters
        run sync_channel_close falsetrue102078577
        run sync_channel_barrier_semaphore 310203075truefalsetrue
        run channel_try_receive 1-5-9

        run concurrent_map ok counters
        run concurrent_map_compound 1000/1000
        run concurrent_map_effects done
        run concurrent_map_inspect ok counters
        run concurrent_map_owned D1D35D5endD4 counters
        run concurrent_map_contention ok counters

        # LAYER_CASES
        run core_collections_map '2345|20314050|220331440550|99|20314050'
        run core_collections_set '2345|true2true099'
        run array_operations "edges sorted"
        run array_comparator DDDDDD counters
        run array_ownership R9D912341M2D2S1D143D3D6D5D4D2D78D89D9 counters
        echo "passed $mode"
    done
done
echo "Collections: $count executions"
